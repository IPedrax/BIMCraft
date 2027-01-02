//! Align Material: where the picture and the surface pattern of a material start on one face of an element, how far they are turned
//! there and how many times as big they are. Both read one alignment, so what lines the pattern up in an elevation lines the picture
//! up in the 3D view.
//!
//! A wall's sides, a pitched roof's slopes and the top of a floor, a ceiling or a toposolid hold it where their surface patterns
//! always did (`fills::side`, `fills::slope`, `pattern_origin`), so Align, Rotate, Move and the padlock of patterns go on with it. Any
//! other face (a wall's end, a column's side, a face of a component, a slab's edge) is an [`Entry`] in its element's `params`, under
//! [`KEY`]: a point of the face and its normal say which it is, in the element's own axes ([`Home`]), so it goes with the element.
//!
//! Only a face told otherwise costs anything: [`told`] is one look at an element, and [`compose`] lays the triangles of the faces it
//! names over what [`super::lay`] worked out.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::lay::{Laid, Lay, Roll};
use super::{P3, PAVED, Scene, Tri, add, basis_of, cross, dot, mul, sub, unit};
use crate::commands::micron;
use crate::fills::side::{self, Side, SidePattern, Start};
use crate::fills::slope::{self, Slope};
use crate::fills::{Scale, lock};
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, Model, Wall};
use crate::walls;

/// The key of an element's `params` its aligned faces are under.
pub const KEY: &str = "Material Alignment";

/// The most faces of one element that are entries.
const MAX_FACES: usize = 256;
/// How square two normals must be to be of one way a face looks: the cosine of 25°.
const SAME_WAY: f64 = 0.9;
/// The most planes an element's flat faces are told apart by.
const MAX_PLANES: usize = 4096;

/// A face that is an entry of its element: which it is, by a point of it and its normal; where its picture and its pattern start;
/// how far they are turned, degrees counter-clockwise as whoever looks at it sees them; and how many times as big they are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    at: P3,
    normal: P3,
    origin: P3,
    #[serde(default, skip_serializing_if = "is_zero")]
    angle: f64,
    #[serde(default, skip_serializing_if = "Scale::is_one")]
    scale: Scale,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Which face, by what holds how it is aligned.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Side(Side),
    /// The slope that rises from this edge of the roof's footprint.
    Slope(u32),
    /// What faces up of a floor, a ceiling or a toposolid, laid in plan however it folds.
    Top,
    /// A ceiling's underside, laid as its reflected plan is.
    Under,
    Face {
        at: P3,
        normal: P3,
    },
}

/// A face told where its picture starts, in the model.
#[derive(Clone, Copy, Debug)]
pub(super) struct Told {
    on: On,
    origin: P3,
    angle: f64,
    scale: f64,
}

/// An element's own axes, unit and square to each other: what an [`Entry`] is measured in.
struct Home {
    at: P3,
    axes: [P3; 3],
}

impl Home {
    fn upright(at: P3, x: P2) -> Home {
        Home { at, axes: [[x.0, x.1, 0.0], [-x.1, x.0, 0.0], [0.0, 0.0, 1.0]] }
    }

    /// Of element `e`, and whether it goes with the element by itself: one with no axes of its own is measured from the project's zero,
    /// and what moves it moves its entries ([`moved`]).
    fn of(m: &Model, e: &Element) -> (Home, bool) {
        let along = |w: &Wall, s: f64| {
            let axis = walls::Axis::of(w);
            let p = axis.at(s, 0.0);
            Home::upright([p.0, p.1, m.own_base(w)], axis.tangent(s))
        };
        let home = match e {
            Element::Component(c) => {
                let p = m.component_placement(c);
                Home { at: p.origin, axes: p.axes }
            }
            Element::Wall(w) => along(w, 0.0),
            Element::Door(o) | Element::Window(o) => match m.elements.get(o.host) {
                Some(Element::Wall(w)) => along(w, o.offset),
                _ => return (Home::upright([0.0; 3], P2(1.0, 0.0)), false),
            },
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => {
                let (sin, cos) = c.angle.to_radians().sin_cos();
                Home::upright([c.at.0, c.at.1, m.column_span(e).0], P2(cos, sin))
            }
            _ => return (Home::upright([0.0; 3], P2(1.0, 0.0)), false),
        };
        let sound = home.at.iter().chain(home.axes.iter().flatten()).all(|v| v.is_finite())
            && (0..3).all(|i| (0..3).all(|k| (dot(home.axes[i], home.axes[k]) - f64::from(u8::from(i == k))).abs() < 1e-6));
        if sound { (home, true) } else { (Home::upright([0.0; 3], P2(1.0, 0.0)), false) }
    }

    fn way_out(&self, v: P3) -> P3 {
        add(add(mul(self.axes[0], v[0]), mul(self.axes[1], v[1])), mul(self.axes[2], v[2]))
    }

    fn out(&self, p: P3) -> P3 {
        add(self.at, self.way_out(p))
    }

    fn way_in(&self, v: P3) -> P3 {
        self.axes.map(|a| dot(a, v))
    }

    fn inside(&self, p: P3) -> P3 {
        self.way_in(sub(p, self.at))
    }
}

/// The entries of `e`; none it can't read, which the model's check refuses.
fn entries(e: &Element) -> Vec<Entry> {
    e.params().and_then(|p| p.get(KEY)).and_then(|v| Vec::deserialize(v).ok()).unwrap_or_default()
}

/// Whether the [`KEY`] of an element's `params` holds what it may.
pub(crate) fn check_value(who: &str, v: &Value) -> Result<(), String> {
    let of = Vec::<Entry>::deserialize(v)
        .map_err(|e| format!("{who}: `{KEY}` lists faces as `align_material` holds them, {{at, normal, origin, angle?, scale?}}: {e}"))?;
    if of.len() > MAX_FACES {
        return Err(format!("{who}: `{KEY}` holds {} faces, more than {MAX_FACES}", of.len()));
    }
    for f in of {
        if !f.at.iter().chain(&f.origin).chain(&f.normal).all(|x| x.is_finite() && x.abs() <= 4.0 * MAX_COORD) {
            return Err(format!("{who}: a face in `{KEY}` is placed by numbers within {MAX_COORD} mm"));
        }
        if !(f.angle.is_finite() && f.angle.abs() <= 360.0) {
            return Err(format!("{who}: a face's `angle` in `{KEY}` is degrees between -360 and 360"));
        }
        f.scale.check(who, "scale")?;
    }
    Ok(())
}

/// The point the pattern on `side` of wall `w` starts at, in the model.
fn side_start(m: &Model, w: &Wall, side: Side) -> P3 {
    let (start, unset) = (w.surface_patterns.of(side).start, side::unset(m, w));
    let base = m.own_base(w);
    let (exterior, interior) = walls::faces_at(m, w, Some(base));
    let axis = walls::Axis::of(w);
    let along = start.0.unwrap_or(unset.0);
    let at = axis.at(along, if side == Side::Exterior { exterior } else { interior });
    let (left, (sin, cos)) = (axis.tangent(along).perp(), side::lean(w).sin_cos());
    let up = start.1.unwrap_or(unset.1);
    [at.0 + left.0 * sin * up, at.1 + left.1 * sin * up, base + cos * up]
}

/// The faces of element `id` told where their pictures start: none of nearly every element, which one look says.
pub(super) fn told(m: &Model, id: Id) -> Vec<Told> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let mut out = Vec::new();
    match e {
        Element::Wall(w) if !w.surface_patterns.is_none() => {
            for side in [Side::Exterior, Side::Interior] {
                let is = w.surface_patterns.of(side);
                if is.start != Start::default() || is.angle != 0.0 || !is.scale.is_one() {
                    out.push(Told { on: On::Side(side), origin: side_start(m, w, side), angle: is.angle, scale: is.scale.0 });
                }
            }
        }
        Element::Roof(r) if !r.surface_patterns.is_empty() => {
            let slopes = m.roof_slopes_kept(id);
            for p in &r.surface_patterns {
                if let Some(s) = slopes.iter().find(|s| s.edges.contains(&(p.edge as usize))) {
                    out.push(Told { on: On::Slope(p.edge), origin: s.starts(), angle: p.angle, scale: p.scale.0 });
                }
            }
        }
        // Turned and moved, a texture follows by its frame alone (`super::pattern_frame`).
        Element::Floor(f) if !f.pattern_scale.is_one() => out.push(in_plan(On::Top, f.pattern_origin, f.pattern_angle, f.pattern_scale)),
        Element::Toposolid(t) if !t.pattern_scale.is_one() => {
            out.push(in_plan(On::Top, t.pattern_origin, t.pattern_angle, t.pattern_scale));
        }
        Element::Ceiling(c) if c.pattern_origin.is_some() || c.pattern_angle != 0.0 || !c.pattern_scale.is_one() => {
            for on in [On::Top, On::Under] {
                out.push(in_plan(on, lock::ceiling_start(m, c), c.pattern_angle, c.pattern_scale));
            }
        }
        _ => {}
    }
    if e.params().is_some_and(|p| p.contains_key(KEY)) {
        let (home, _) = Home::of(m, e);
        out.extend(entries(e).into_iter().map(|f| Told {
            on: On::Face { at: home.out(f.at), normal: home.way_out(f.normal) },
            origin: home.out(f.origin),
            angle: f.angle,
            scale: f.scale.0,
        }));
    }
    out
}

fn in_plan(on: On, at: P2, angle: f64, scale: Scale) -> Told {
    // Seen from below, what turns one way in plan turns the other.
    Told { on, origin: [at.0, at.1, 0.0], angle: if on == On::Under { -angle } else { angle }, scale: scale.0 }
}

/// How `n`, a face's normal, has its picture laid before anybody tells it: across, up.
fn flat_lay(on: On, n: P3) -> Lay {
    let [across, up] = match on {
        On::Top => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        On::Under => [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        _ => {
            let [across, up, _] = basis_of(n, None);
            [across, up]
        }
    };
    let axes = [across, up, cross(across, up)];
    Lay { roll: Roll::Plane, origin: [0.0; 3], axes, turn: [[1.0, 0.0], [0.0, 1.0]], shift: [0.0; 2] }
}

/// `lay` with its picture started at `from` of what it lays, turned `angle` degrees there and `scale` times as big.
fn turned(lay: &Lay, from: P2, angle: f64, scale: f64) -> Lay {
    let (sin, cos) = angle.to_radians().sin_cos();
    let into = |a: f64, b: f64| [(cos * a + sin * b) / scale, (cos * b - sin * a) / scale];
    let [[ax, bx], [ay, by]] = lay.turn;
    let ([px, py], [qx, qy]) = (into(ax, ay), into(bx, by));
    Lay { turn: [[px, qx], [py, qy]], shift: into(lay.shift[0] - from.0, lay.shift[1] - from.1), ..*lay }
}

fn normal(p: &[P3; 3]) -> P3 {
    unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
}

/// Which face each of an element's triangles `own` is on: those of one curved surface (`curved`, as [`super::lay`] has them), and
/// those of one plane.
fn faces_of(own: &[Tri], curved: &[Option<usize>]) -> Vec<usize> {
    let past = curved.iter().flatten().max().map_or(0, |k| k + 1);
    let mut planes: Vec<(P3, f64, u32)> = Vec::new();
    own.iter()
        .enumerate()
        .map(|(k, t)| {
            if let Some(k) = curved.get(k).copied().flatten() {
                return k;
            }
            let n = normal(&t.p);
            let off = dot(n, t.p[0]);
            let same = |(m, o, tex): &(P3, f64, u32)| *tex == t.texture() && dot(*m, n) > 1.0 - 1e-6 && (o - off).abs() < 0.1;
            // Those of one face come together, so the last ones are asked first.
            let at = planes.iter().rposition(same).unwrap_or_else(|| {
                if planes.len() < MAX_PLANES {
                    planes.push((n, off, t.texture()));
                }
                planes.len() - 1
            });
            past + at
        })
        .collect()
}

/// How far `p` is from triangle `t`.
fn apart(p: P3, t: &[P3; 3]) -> f64 {
    let n = normal(t);
    let off = dot(n, sub(p, t[0]));
    let on = sub(p, mul(n, off));
    let edge = |a: P3, b: P3| {
        let (u, v) = (sub(b, a), sub(p, a));
        let k = (dot(u, v) / dot(u, u).max(1e-12)).clamp(0.0, 1.0);
        let d = sub(v, mul(u, k));
        dot(d, d).sqrt()
    };
    let inside = (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(on, t[i])), n) >= 0.0);
    if inside && off.is_finite() {
        return off.abs();
    }
    (0..3).map(|i| edge(t[i], t[(i + 1) % 3])).fold(f64::INFINITY, f64::min)
}

/// Of the triangles `of` of `own`, the one nearest `p`.
fn nearest(own: &[Tri], of: impl Iterator<Item = usize>, p: P3) -> Option<usize> {
    of.filter_map(|k| Some((k, apart(p, &own.get(k)?.p)))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k)
}

/// The triangles `own` of element `id` on the face `on`, those of each surface it is made of apart. `names` says which face of a wall
/// or of a slab each is on.
fn members(m: &Model, id: Id, own: &[Tri], names: &[&'static str], faces: &[usize], on: On) -> Vec<Vec<usize>> {
    let up = |k: usize| own.get(k).map_or(0.0, |t| normal(&t.p)[2]);
    let named = |k: &usize, name: &str| names.get(*k) == Some(&name);
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut put = |k: usize| {
        if let Some(face) = faces.get(k) {
            out.entry(*face).or_default().push(k);
        }
    };
    match on {
        On::Side(side) => (0..own.len()).filter(|k| named(k, side.name())).for_each(put),
        On::Slope(edge) => {
            let slopes = m.roof_slopes_kept(id);
            let Some(s) = slopes.iter().find(|s| s.edges.contains(&(edge as usize))) else { return Vec::new() };
            (0..own.len()).filter(|k| named(k, "top") && own.get(*k).is_some_and(|t| on_slope(s, &t.p))).for_each(put);
        }
        On::Top => return vec![(0..own.len()).filter(|k| up(*k) > PAVED).collect()],
        On::Under => return vec![(0..own.len()).filter(|k| up(*k) < -PAVED).collect()],
        On::Face { at, normal: way } => {
            let looks = |k: &usize| own.get(*k).is_some_and(|t| dot(normal(&t.p), way) > SAME_WAY);
            let Some(face) = nearest(own, (0..own.len()).filter(looks), at).and_then(|k| faces.get(k)) else { return Vec::new() };
            (0..own.len()).filter(|k| faces.get(*k) == Some(face)).for_each(&mut put);
        }
    }
    out.into_values().collect()
}

fn on_slope(s: &Slope, p: &[P3; 3]) -> bool {
    p.iter().all(|p| (s.top.at(P2(p[0], p[1])) - p[2]).abs() < 0.5)
}

/// Lays over what `out` says of an element's triangles `own` those of the faces `told`. `curved` numbers its curved surfaces.
pub(super) fn compose(m: &Model, id: Id, own: &[Tri], curved: &[Option<usize>], told: &[Told], out: &mut Laid) {
    let faces = faces_of(own, curved);
    let rules = super::rules_of(m, std::iter::once(id));
    let names: Vec<&'static str> = own.iter().map(|t| rules.get(&t.owner).map_or("", |r| r.face(&t.p))).collect();
    let plain = out.clone();
    for t in told {
        for of in members(m, id, own, &names, &faces, t.on) {
            let of: Vec<usize> = of.into_iter().filter(|k| own.get(*k).is_some_and(|t| t.texture() != 0)).collect();
            let Some(near) = nearest(own, of.iter().copied(), t.origin) else { continue };
            let base = |k: usize| {
                let lay = plain.lay(k).copied().filter(|_| !matches!(t.on, On::Top | On::Under));
                lay.or_else(|| Some(flat_lay(t.on, normal(&own.get(k)?.p))))
            };
            let Some(from) = base(near).map(|l| l.at(t.origin)) else { continue };
            // A surface of one picture may be of several lays: an outline's flat strips.
            let mut by_lay: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
            of.iter().for_each(|k| by_lay.entry(plain.index(*k)).or_default().push(*k));
            for tris in by_lay.into_values() {
                if let Some(lay) = tris.first().and_then(|k| base(*k)) {
                    out.told = true;
                    out.put(tris, turned(&lay, P2(from.0, from.1), t.angle, t.scale));
                }
            }
        }
    }
}

/// An element's faces, for picking one of them: its triangles as the 3D view has them, whatever view it is picked in.
#[derive(Clone, Debug)]
pub struct Faces {
    id: Id,
    own: Vec<Tri>,
    names: Vec<&'static str>,
    faces: Vec<usize>,
    lays: Vec<Lay>,
}

/// One face of an element and how its material's picture and pattern lie on it: rolled out flat, mm across it (to the right of whoever
/// looks at it) and up it.
#[derive(Clone, Debug)]
pub struct Face {
    pub id: Id,
    on: On,
    /// What a person calls it.
    pub name: &'static str,
    /// The point of it that was picked, and the way it faces there.
    pub at: P3,
    pub normal: P3,
    pub tris: Vec<[P3; 3]>,
    /// Each triangle rolled out.
    flats: Vec<[P2; 3]>,
    lays: Vec<Lay>,
    /// Where its picture and its pattern start, rolled out; how far they are turned, degrees counter-clockwise; how many times as big.
    pub start: P2,
    pub angle: f64,
    pub scale: f64,
    /// Whether it was told so, not left as it was made.
    pub told: bool,
    /// How big a tile of the picture on it is before it is scaled, mm.
    tile: Option<P2>,
    /// Whether it shows a picture or a pattern at all.
    pub shows: bool,
}

impl Faces {
    /// Of element `id`; none of one with no faces in a 3D view, or with nowhere to hold how they are aligned.
    pub fn of(m: &Model, id: Id) -> Option<Faces> {
        m.elements.get(id)?.params()?;
        let scene = Scene::new_among_cancellable(m, Some(&BTreeSet::from([id])), &|| false)?;
        let own: Vec<Tri> = scene.tris.get(scene.span(id)?.at.clone())?.into_owned();
        // As they lie before anybody tells them, those without a picture too.
        let (laid, curved) = super::lay::plain(m, id, &own, true);
        let rules = super::rules_of(m, std::iter::once(id));
        let names = own.iter().map(|t| rules.get(&t.owner).map_or("", |r| r.face(&t.p))).collect();
        let lays = own
            .iter()
            .enumerate()
            .map(|(k, t)| laid.lay(k).copied().unwrap_or_else(|| flat_lay(On::Face { at: t.p[0], normal: t.p[0] }, normal(&t.p))))
            .collect();
        let faces = faces_of(&own, &curved);
        Some(Faces { id, own, names, faces, lays })
    }

    /// The face a line of sight from `from` along `along` meets first, past `from`; of those facing it.
    pub fn under(&self, m: &Model, from: P3, along: P3) -> Option<Face> {
        let mut best: Option<(f64, usize, P3)> = None;
        for (k, t) in self.own.iter().enumerate() {
            let Some((far, p)) = meets(from, along, &t.p).filter(|(far, p)| *far >= 0.0 && apart(*p, &t.p) < 1e-3) else { continue };
            if best.is_none_or(|(d, ..)| far < d) {
                best = Some((far, k, p));
            }
        }
        best.and_then(|(_, k, p)| self.face(m, k, p))
    }

    /// The face at point `p`: the nearest, of those that face about `normal` where that is given.
    pub fn at(&self, m: &Model, p: P3, way: Option<P3>) -> Option<Face> {
        let looks = |k: &usize| way.is_none_or(|w| self.own.get(*k).is_some_and(|t| dot(normal(&t.p), unit(w)) > SAME_WAY));
        let k = nearest(&self.own, (0..self.own.len()).filter(looks), p)?;
        self.face(m, k, p)
    }

    fn face(&self, m: &Model, k: usize, at: P3) -> Option<Face> {
        let (id, tri, name) = (self.id, self.own.get(k)?, self.names.get(k).copied().unwrap_or(""));
        let e = m.elements.get(id)?;
        let n = normal(&tri.p);
        let trim = tri.vis & crate::family::visibility::SWEEP != 0 || crate::family::visibility::framing(tri.vis) == Some(true);
        let on = match e {
            _ if trim => None,
            Element::Wall(w) if crate::curtain::pattern(m, w).is_none() && crate::imported::live(m, id).is_none() => match name {
                "exterior" => Some(On::Side(Side::Exterior)),
                "interior" => Some(On::Side(Side::Interior)),
                _ => None,
            },
            Element::Roof(_) if name == "top" => m.roof_slopes_kept(id).iter().find(|s| on_slope(s, &tri.p)).map(|s| On::Slope(s.is.edge)),
            Element::Floor(_) | Element::Toposolid(_) | Element::Ceiling(_) if n[2] > PAVED => Some(On::Top),
            Element::Ceiling(_) if n[2] < -PAVED => Some(On::Under),
            _ => None,
        }
        .unwrap_or(On::Face { at, normal: n });
        // The face's own surface alone: a wall's layers have sides that face its way too.
        let of: Vec<usize> = match on {
            On::Top | On::Under => members(m, id, &self.own, &self.names, &self.faces, on).into_iter().flatten().collect(),
            _ => (0..self.own.len()).filter(|i| self.faces.get(*i) == self.faces.get(k)).collect(),
        };
        let planar = matches!(on, On::Top | On::Under).then(|| flat_lay(on, n));
        let lays: Vec<Lay> = of.iter().filter_map(|i| planar.or_else(|| self.lays.get(*i).copied())).collect();
        let tris: Vec<[P3; 3]> = of.iter().filter_map(|i| Some(self.own.get(*i)?.p)).collect();
        let flats = tris.iter().zip(&lays).map(|(t, l)| rolled(t, l)).collect();
        let texture = (tri.texture() as usize).checked_sub(1).and_then(|i| m.materials.values().nth(i)).and_then(|x| x.texture.as_ref());
        let shows = texture.is_some() || patterned(m, id, e, on);
        let mut face = Face {
            id,
            on,
            name: if name.is_empty() { "face" } else { name },
            at,
            normal: n,
            tris,
            flats,
            lays,
            start: P2(0.0, 0.0),
            angle: 0.0,
            scale: 1.0,
            told: false,
            tile: texture.map(|t| P2(t.size[0], t.size[1])),
            shows,
        };
        let known = told(m, id).into_iter().find(|t| match (t.on, on) {
            (On::Face { .. }, On::Face { .. }) => {
                members(m, id, &self.own, &self.names, &self.faces, t.on).iter().any(|of| of.contains(&k))
            }
            (a, b) => a == b || matches!((a, b), (On::Slope(p), On::Slope(q)) if same_slope(m, id, p, q)),
        });
        let from = match (&known, e) {
            (Some(t), _) => Some(t.origin),
            // Told or not, a floor's and a ground's picture starts where its pattern does.
            (None, Element::Floor(f)) if on == On::Top => Some([f.pattern_origin.0, f.pattern_origin.1, 0.0]),
            (None, Element::Toposolid(t)) if on == On::Top => Some([t.pattern_origin.0, t.pattern_origin.1, 0.0]),
            // With no picture, where its pattern does.
            (None, Element::Wall(w)) if texture.is_none() => match on {
                On::Side(side) => Some(side_start(m, w, side)),
                _ => None,
            },
            (None, Element::Roof(_)) if texture.is_none() => match on {
                On::Slope(edge) => slope::of(m, id, edge).ok().map(|s| s.starts()),
                _ => None,
            },
            _ => None,
        };
        if let Some(from) = from {
            face.start = face.flat(from);
        }
        match (&known, e) {
            (Some(t), _) => (face.angle, face.scale, face.told) = (t.angle, t.scale, true),
            // Moved or turned alone, it is told all the same: its frame lays it, with no lay of its own.
            (None, Element::Floor(f)) if on == On::Top => {
                (face.angle, face.told) = (f.pattern_angle, f.pattern_angle != 0.0 || f.pattern_origin != P2(0.0, 0.0));
            }
            (None, Element::Toposolid(t)) if on == On::Top => {
                (face.angle, face.told) = (t.pattern_angle, t.pattern_angle != 0.0 || t.pattern_origin != P2(0.0, 0.0));
            }
            _ => {}
        }
        Some(face)
    }
}

fn same_slope(m: &Model, id: Id, a: u32, b: u32) -> bool {
    m.roof_slopes_kept(id).iter().any(|s| s.edges.contains(&(a as usize)) && s.edges.contains(&(b as usize)))
}

/// Whether the face `on` of element `id` shows a pattern of lines where a drawing draws it.
fn patterned(m: &Model, id: Id, e: &Element, on: On) -> bool {
    let name = match on {
        On::Side(side) => side.name(),
        On::Slope(_) | On::Top => "top",
        On::Under => "bottom",
        On::Face { .. } => return false,
    };
    // A ground is of one material; a ceiling's tiles are its pattern.
    let material = match e {
        Element::Toposolid(t) => m.type_layers("toposolid", &t.type_name).first().map(|l| Cow::Borrowed(l.material.as_str())),
        _ => crate::render::material_of(m, id, e, name, None).flatten(),
    };
    let tiles = matches!(e, Element::Ceiling(c) if m.types.ceiling.get(&c.type_name).is_some_and(|t| t.grid > 0.0));
    tiles
        || material.and_then(|n| m.materials.get(n.as_ref())).is_some_and(|x| {
            x.surface_image.is_some()
                || x.surface_pattern.is_some()
                || x.surface_background.is_some()
                || x.surface != crate::model::Pattern::None
        })
}

/// Triangle `t` rolled out by `lay`, all of it on the side of a seam its middle is.
fn rolled(t: &[P3; 3], lay: &Lay) -> [P2; 3] {
    let middle = mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
    t.map(|p| {
        let (x, y) = lay.at(add(p, mul(sub(middle, p), 1e-6)));
        P2(x, y)
    })
}

/// How far along `along` from `from` the plane of triangle `t` is, and where; of a triangle that faces it.
fn meets(from: P3, along: P3, t: &[P3; 3]) -> Option<(f64, P3)> {
    let n = normal(t);
    let facing = dot(n, along);
    let far = dot(n, sub(t[0], from)) / facing;
    (facing < -1e-9 && far.is_finite()).then(|| (far, add(from, mul(along, far))))
}

impl Face {
    /// Where point `p` of it is, rolled out.
    pub fn flat(&self, p: P3) -> P2 {
        let near = self.tris.iter().enumerate().map(|(k, t)| (k, apart(p, t))).min_by(|a, b| a.1.total_cmp(&b.1));
        near.and_then(|(k, _)| self.lays.get(k)).map_or(P2(0.0, 0.0), |l| {
            let (x, y) = l.at(p);
            P2(x, y)
        })
    }

    /// Where `q` of it rolled out is in the model. Past its edges, on the plane of its nearest triangle.
    pub fn point(&self, q: P2) -> P3 {
        let away = |f: &[P2; 3]| {
            if geom::contains(f, q) {
                return 0.0;
            }
            (0..3).map(|i| geom::dist_to_segment(q, f[i], f[(i + 1) % 3])).fold(f64::INFINITY, f64::min)
        };
        // Once round a round face is where it was.
        let on = |q: P2| self.flats.iter().any(|f| geom::contains(f, q));
        let q = match self.round() {
            Some(once) if !on(q) => [q + once, q - once].into_iter().find(|p| on(*p)).unwrap_or(q),
            _ => q,
        };
        let sound = |(_, f): &(&[P3; 3], &[P2; 3])| (f[1] - f[0]).cross(f[2] - f[0]).abs() > 1e-9;
        let near = self.tris.iter().zip(&self.flats).filter(sound).min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        let Some((t, f)) = near else { return self.at };
        let (u, v, w) = (f[1] - f[0], f[2] - f[0], q - f[0]);
        let k = 1.0 / u.cross(v);
        let (a, b) = (w.cross(v) * k, u.cross(w) * k);
        add(t[0], add(mul(sub(t[1], t[0]), a), mul(sub(t[2], t[0]), b)))
    }

    /// Where a line of sight from `from` along `along` meets it, or past its edges the plane it is nearest there.
    pub fn hit(&self, from: P3, along: P3) -> Option<P3> {
        let met = self.tris.iter().filter_map(|t| {
            let (far, p) = meets(from, along, t)?;
            Some((apart(p, t), far, p))
        });
        // On it, the one in front; off it, the nearest.
        met.filter(|(_, far, _)| *far >= 0.0)
            .min_by(|a, b| {
                (a.0 > 1e-3).cmp(&(b.0 > 1e-3)).then(if a.0 > 1e-3 && b.0 > 1e-3 { a.0.total_cmp(&b.0) } else { a.1.total_cmp(&b.1) })
            })
            .map(|(.., p)| p)
    }

    /// Where its handle stands: where its picture starts, or the repeat of that nearest the middle of the face, so taking hold of it
    /// moves nothing. A pattern alone whose start is off the face starts at the middle.
    pub fn handle(&self) -> P2 {
        let (lo, hi) = self
            .flats
            .iter()
            .flatten()
            .fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
                (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
            });
        if (lo.0..=hi.0).contains(&self.start.0) && (lo.1..=hi.1).contains(&self.start.1) {
            return self.start;
        }
        let middle = (lo + hi) * 0.5;
        let Some(tile) = self.tile.filter(|t| t.0 > 0.0 && t.1 > 0.0) else { return middle };
        let q = self.in_picture(middle);
        self.out_of_picture(P2((q.0 / tile.0).round() * tile.0, (q.1 / tile.1).round() * tile.1))
    }

    /// Where `q` of it rolled out is in the picture as the material makes it, mm.
    fn in_picture(&self, q: P2) -> P2 {
        let ((sin, cos), d) = (self.angle.to_radians().sin_cos(), q - self.start);
        P2(d.0 * cos + d.1 * sin, d.1 * cos - d.0 * sin) * (1.0 / self.scale)
    }

    fn out_of_picture(&self, p: P2) -> P2 {
        let ((sin, cos), p) = (self.angle.to_radians().sin_cos(), p * self.scale);
        self.start + P2(p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos)
    }

    /// The same face with its picture started at `start`, turned and scaled so.
    pub fn aligned(&self, start: P2, angle: f64, scale: f64) -> Face {
        Face { start, angle: whole_turn(angle), scale: scale.clamp(Scale::LEAST, Scale::MOST), told: true, ..self.clone() }
    }

    /// The edges of the tiles of its picture over it: no more than `most` lines, and none at all of more than that. What a front end
    /// draws while it is dragged.
    pub fn tiles(&self, most: usize) -> Vec<[P3; 2]> {
        let Some(tile) = self.tile.filter(|t| t.0 > 0.0 && t.1 > 0.0) else { return Vec::new() };
        let mut out = Vec::new();
        for (t, f) in self.tris.iter().zip(&self.flats) {
            let f = f.map(|q| self.in_picture(q));
            // The lines where the first coordinate is a whole number of tiles, then where the second is.
            for (size, of) in [(tile.0, (|p: P2| p.0) as fn(P2) -> f64), (tile.1, |p: P2| p.1)] {
                let f = f.map(of);
                let (lo, hi) = f.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
                let (mut k, last) = ((lo / size).ceil(), (hi / size).floor());
                if !(last - k).is_finite() || last - k > most as f64 {
                    return Vec::new();
                }
                while k <= last {
                    let x = k * size;
                    let ends = (0..3).filter_map(|i| {
                        let j = (i + 1) % 3;
                        ((f[i] <= x) != (f[j] <= x)).then(|| add(t[i], mul(sub(t[j], t[i]), (x - f[i]) / (f[j] - f[i]))))
                    });
                    if let [a, b] = ends.collect::<Vec<P3>>()[..] {
                        if out.len() >= most {
                            return Vec::new();
                        }
                        out.push([a, b]);
                    }
                    k += 1.0;
                }
            }
        }
        out
    }

    /// How far across and up it, rolled out, once round it goes: none of a flat face.
    fn round(&self) -> Option<P2> {
        let lay = self.lays.first()?;
        let (Roll::Round { radius, .. } | Roll::Sphere { radius }) = lay.roll else { return None };
        let long = std::f64::consts::TAU * radius;
        Some(P2(long * lay.turn[0][0], long * lay.turn[1][0]))
    }

    /// `q` of it, or the same point once round it, whichever is nearer `to`: what a drag over a round face's seam goes on from.
    pub fn nearest_to(&self, q: P2, to: P2) -> P2 {
        let Some(once) = self.round() else { return q };
        [q, q + once, q - once].into_iter().min_by(|a, b| a.dist(to).total_cmp(&b.dist(to))).unwrap_or(q)
    }

    /// What `align_material` is given for the face to lie as it does here.
    pub fn params(&self) -> Value {
        json!({"id": self.id, "at": self.at, "normal": self.normal, "origin": self.point(self.start), "angle": self.angle, "scale": self.scale})
    }
}

/// `a` degrees, more than -180 and up to 180: unlike a pattern's, half a turn stands a picture on its head.
fn whole_turn(a: f64) -> f64 {
    let a = (a * 1e6).round() / 1e6;
    let a = a.rem_euclid(360.0);
    if a > 180.0 { a - 360.0 } else { a }
}

/// Holds in `m` that `face` lies as it says: `face.start`, its angle and its scale; or, `reset`, as it was made.
pub(crate) fn put(m: &mut Model, face: &Face, origin: P3, reset: bool) -> Result<(), String> {
    let (id, angle, scale) = (face.id, whole_turn(face.angle), Scale((face.scale * 1e9).round() / 1e9));
    let round = |p: P3| p.map(|v| (v * 1e3).round() / 1e3 + 0.0);
    let e = m.elements.get(id).ok_or_else(|| format!("no element {id}"))?;
    let missing = || format!("element {id} holds no alignment of its faces");
    match (face.on, e) {
        (On::Side(side), Element::Wall(w)) => {
            let (along, _) = walls::Axis::of(w).project(P2(origin[0], origin[1]));
            let up = (origin[2] - m.own_base(w)) / side::lean(w).cos();
            let to = micron(P2(along, up));
            let was = w.surface_patterns.of(side);
            let now = if reset {
                SidePattern::default()
            } else {
                SidePattern { start: Start(Some(to.0), Some(to.1)), angle, scale, lock: was.lock }
            };
            if let Some(Element::Wall(w)) = m.elements.get_mut(id) {
                w.surface_patterns.set(side, now);
            }
        }
        (On::Slope(edge), Element::Roof(_)) => {
            let s = slope::of(m, id, edge)?;
            let start = if reset { Start::default() } else { s.start_at(origin) };
            let (angle, scale) = if reset { (0.0, Scale::default()) } else { (angle, scale) };
            if let Some(Element::Roof(r)) = m.elements.get_mut(id) {
                slope::put(r, &s.edges, slope::SlopePattern { edge: s.is.edge, start, angle, scale });
            }
        }
        (On::Top | On::Under, _) => {
            let at = micron(P2(origin[0], origin[1]));
            let angle = if face.on == On::Under { whole_turn(-angle) } else { angle };
            let (at, angle, scale) = if reset { (None, 0.0, Scale::default()) } else { (Some(at), angle, scale) };
            match m.elements.get_mut(id) {
                Some(Element::Floor(f)) => (f.pattern_origin, f.pattern_angle, f.pattern_scale) = (at.unwrap_or_default(), angle, scale),
                Some(Element::Toposolid(t)) => {
                    (t.pattern_origin, t.pattern_angle, t.pattern_scale) = (at.unwrap_or_default(), angle, scale)
                }
                Some(Element::Ceiling(c)) => (c.pattern_origin, c.pattern_angle, c.pattern_scale) = (at, angle, scale),
                _ => return Err(missing()),
            }
        }
        (On::Face { at, normal }, e) => {
            let (home, _) = Home::of(m, e);
            let faces = Faces::of(m, id).ok_or_else(missing)?;
            // What was said of the same face before.
            let mut kept: Vec<Entry> = entries(e);
            let here = |p: P3, n: P3| {
                members(m, id, &faces.own, &faces.names, &faces.faces, On::Face { at: p, normal: n }).into_iter().flatten().next()
            };
            let this = here(at, normal);
            kept.retain(|f| here(home.out(f.at), home.way_out(f.normal)) != this);
            if !reset {
                let way = home.way_in(normal).map(|v| (v * 1e9).round() / 1e9 + 0.0);
                kept.push(Entry { at: round(home.inside(at)), normal: way, origin: round(home.inside(origin)), angle, scale });
            }
            let params = m.elements.get_mut(id).and_then(Element::params_mut).ok_or_else(missing)?;
            if kept.is_empty() {
                params.remove(KEY);
            } else {
                params.insert(KEY.into(), json!(kept));
            }
        }
        _ => return Err(missing()),
    }
    Ok(())
}

/// The entries of `e`, taken by `map` as what moves it takes it: of an element measured from the project's zero.
pub(crate) fn moved(m: &Model, e: &mut Element, map: &dyn Fn(P2) -> P2) {
    if e.params().is_none_or(|p| !p.contains_key(KEY)) || Home::of(m, e).1 {
        return;
    }
    let point = |p: P3| {
        let q = micron(map(P2(p[0], p[1])));
        [q.0, q.1, p[2]]
    };
    let zero = map(P2(0.0, 0.0));
    let all: Vec<Entry> = entries(e)
        .into_iter()
        .map(|f| {
            let n = map(P2(f.normal[0], f.normal[1])) - zero;
            Entry { at: point(f.at), origin: point(f.origin), normal: [n.0, n.1, f.normal[2]], ..f }
        })
        .collect();
    if let Some(params) = e.params_mut() {
        params.insert(KEY.into(), json!(all));
    }
}
