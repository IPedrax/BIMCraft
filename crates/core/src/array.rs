//! Arrays, as Revit's Array (AR) with Archicad's ways of laying the copies out ([arrays](../../../docs/areas/arrays.md)).
//!
//! `array` copies a selection a number of times: along a line (linear), round a centre (radial), in rows and columns
//! (matrix), along a path (a line, an arc, a polyline or a spline, each copy turned with it or not), or straight up
//! (elevate). How far apart is given as Revit's Move To says it: the second item's place (`second`, Archicad's Increment),
//! the last item's (`last`, Archicad's Distribute), or the end one space past the last (`last_space`, Archicad's
//! Distribute −1); Archicad's Spread (a spacing, the count from how far the cursor went) is the window's, which gives the
//! count it comes to. Its steps are in space: `to` and `to2` may rise (`[dx, dy, dz]`), and a radial array may turn round
//! any axis, so an array drawn in a section, an elevation or on a 3D view's tilted work plane goes up as well as along.
//!
//! With `group` (on, as Revit's Group and Associate is), the selection becomes a group (or is one already) and each item
//! is a group of its type, kept by an [`Array`] element: a change to the group type (Edit Group) is a change to every item,
//! and `edit_array` changes the count, the spacing or the angle, adding or deleting items. A door or a window arrays along
//! its wall, its items doors or windows of that wall kept alike: a change to one (its type, its size, a flip) is a change
//! to all. Each item's place is worked out when the array is made or changed and kept ([`Array::places`]), absolute, so
//! nothing lays an array out again to draw it.
//!
//! After every command [`keep`] holds the items to the array: a group deleted or ungrouped leaves its place empty; all the
//! items moved, turned or mirrored together move the array; one item of a linear array or a matrix moved respaces the rest
//! about the first, as Revit's does. Anything else that moves an item on its own is refused, saying what to do. Without
//! `group` the copies are plain elements, each on its own.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{self, Motion, bad, element_id, flag, ids_param, num, only, string};
use crate::curves::{Curve, Fields};
use crate::engine::Session;
use crate::geom::P2;
use crate::groups::{self, Kind as GroupKind, ModelGroup, instance};
use crate::ids::{Changed, Guid, Id};
use crate::model::{DetailGroup, Element, MAX_COORD, Model, Opening, TOL};
use crate::walls::Axis;

type R = Result<Value, String>;

/// The most items an array holds, its rows times its columns.
pub const MAX_ITEMS: usize = 1000;

/// The most elements one array command makes.
pub const MAX_MADE: usize = 100_000;

/// How an array's items stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// One after another along a line, `to` apart (or to the last).
    #[default]
    Linear,
    /// Round `centre`, `angle` degrees apart (or to the last).
    Radial,
    /// In rows and columns: `count` along `to`, `rows` along `to2`.
    Matrix,
    /// Along `path`, `spacing` apart along it (or to its end).
    Path,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Linear => "linear",
            Kind::Radial => "radial",
            Kind::Matrix => "matrix",
            Kind::Path => "path",
        }
    }
}

/// What an array's spacing measures to, as Revit's Move To.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// To the second item: a new count keeps the spacing (Revit's 2nd, Archicad's Increment).
    #[default]
    Second,
    /// To the last item: a new count keeps the last where it is, the items spread between (Revit's Last, Archicad's
    /// Distribute). A radial array of a whole turn, or along a closed path, spreads round it with none on the first.
    Last,
    /// To one space past the last (Archicad's Distribute −1): the items divide the length into `count` spaces.
    LastSpace,
    /// Between the two ends, neither taken: the items divide the length into `count` + 1 spaces, as a sash's bars its lights.
    /// A family's array of 3D parts alone takes it (`family/groups.rs`), as nothing stands where its parts are drawn.
    Between,
}

impl Fit {
    pub fn name(self) -> &'static str {
        match self {
            Fit::Second => "second",
            Fit::Last => "last",
            Fit::LastSpace => "last_space",
            Fit::Between => "between",
        }
    }

    fn named(c: &str, s: &str) -> Result<Fit, String> {
        match s {
            "second" | "2nd" => Ok(Fit::Second),
            "last" => Ok(Fit::Last),
            "last_space" => Ok(Fit::LastSpace),
            _ => Err(bad(
                c,
                format!("`fit` is second (to the second item), last (to the last) or last_space (one space past the last), not `{s}`"),
            )),
        }
    }

    /// How many spaces it divides a length into, of `n` items; `whole`, a full turn or a closed path.
    pub fn spaces(self, n: usize, whole: bool) -> f64 {
        let (count, n) = (n as f64, n.max(2) as f64);
        match self {
            Fit::Second => 1.0,
            Fit::Last if whole => n,
            Fit::Last => n - 1.0,
            Fit::LastSpace => n,
            Fit::Between => count + 1.0,
        }
    }
}

/// Where an item stands: its origin in plan (x, y), how high (its group's offset over its level, its opening's sill), and
/// its angle in degrees. A door's or a window's is along its wall: x how far from the wall's start, y nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place(pub [f64; 4]);

impl Place {
    pub fn at(self) -> P2 {
        P2(self.0[0], self.0[1])
    }

    pub fn z(self) -> f64 {
        self.0[2]
    }

    pub fn angle(self) -> f64 {
        self.0[3]
    }

    fn of(at: P2, z: f64, angle: f64) -> Place {
        Place([at.0, at.1, z, angle])
    }

    fn sound(self) -> bool {
        self.0.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)
    }
}

/// An array, as Revit's Group and Associate keeps one: its items are groups of type `group_type` (or, with `host`, doors or
/// windows of one wall), laid out from the first's place (`at`, `rise`, `turn`) by its kind, each where [`Array::places`]
/// keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Array {
    pub kind: Kind,
    /// Items along it (a matrix's columns), the first among them.
    pub count: usize,
    /// A matrix's rows; 1 for the others.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub rows: usize,
    #[serde(default, skip_serializing_if = "is_second")]
    pub fit: Fit,
    /// Linear and matrix: where `fit` says the items reach from the first, mm in plan.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub to: P2,
    /// How far `to` rises, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub up: f64,
    /// A matrix's second direction, as `to`.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub to2: P2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub up2: f64,
    /// Radial: the point the items turn round.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub centre: P2,
    /// Radial: the centre's height, measured as the items' are.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub centre_z: f64,
    /// Radial: the way the axis points, a unit vector; straight up when none (a positive angle counter-clockwise seen from
    /// above). Round an axis that isn't upright the items swing round it and stay upright, unturned, as nothing of a model
    /// leans.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    /// Radial: how far, in degrees counter-clockwise, `fit` says the items reach.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// Path: the line the items go along, from its start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Fields>,
    /// Path: how far apart along it, mm, with `fit` second.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub spacing: f64,
    /// Path: each item turned with the path as it runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rotate: bool,
    /// The first item's place, where it stands even when it has gone.
    pub at: P2,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rise: f64,
    /// Its items are detail groups (in one view), not model groups.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detail: bool,
    /// Its items are doors or windows of this wall, laid out along it: `at`, `to` and `to2` mm along it from its start
    /// (their y nothing), `rise`, `up` and `up2` mm up from its base (their sills).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<Guid>,
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub group_type: String,
    /// Each item, a matrix's row after row; nil where it has gone.
    pub members: Vec<Guid>,
    /// Each item's place, as the array laid it out when it was made or last changed: kept, so it is never laid out again
    /// but by a change to the array.
    #[serde(default)]
    pub places: Vec<Place>,
}

fn one() -> usize {
    1
}

fn is_one(n: &usize) -> bool {
    *n == 1
}

fn is_second(f: &Fit) -> bool {
    *f == Fit::Second
}

fn is_origin(p: &P2) -> bool {
    *p == P2(0.0, 0.0)
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// What takes the first item to another: moved by `by` and raised by `rise`, then turned `turn` degrees about `about`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    pub by: P2,
    pub rise: f64,
    pub about: P2,
    pub turn: f64,
}

impl Rigid {
    pub const NONE: Rigid = Rigid { by: P2(0.0, 0.0), rise: 0.0, about: P2(0.0, 0.0), turn: 0.0 };

    /// Point `q` of the first item, where it is in this one, in plan.
    pub fn map(&self, q: P2) -> P2 {
        turned(q + self.by, self.about, self.turn)
    }
}

/// `q` turned `deg` degrees counter-clockwise about `about`.
pub fn turned(q: P2, about: P2, deg: f64) -> P2 {
    if deg == 0.0 {
        return q;
    }
    let (s, c) = deg.to_radians().sin_cos();
    let d = q - about;
    about + P2(d.0 * c - d.1 * s, d.0 * s + d.1 * c)
}

/// How a direction turned, degrees counter-clockwise.
fn heading(v: P2) -> f64 {
    v.1.atan2(v.0).to_degrees()
}

type V3 = [f64; 3];

fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len3(a: V3) -> f64 {
    dot3(a, a).sqrt()
}

/// `v` turned `deg` degrees round unit axis `k` (counter-clockwise looking down it toward its foot).
fn rodrigues(v: V3, k: V3, deg: f64) -> V3 {
    let (s, c) = deg.to_radians().sin_cos();
    let kv = cross3(k, v);
    let d = dot3(k, v) * (1.0 - c);
    std::array::from_fn(|i| v[i] * c + kv[i] * s + k[i] * d)
}

fn round_z(z: f64) -> f64 {
    (z * 1e3).round() / 1e3 + 0.0
}

/// A path's points as drawn, with how far along it each is and its parameter there.
struct Walk {
    curve: Curve,
    points: Vec<(f64, f64, P2)>,
    closed: bool,
}

impl Walk {
    fn of(c: &Curve) -> Walk {
        let mut points = Vec::new();
        let mut along = 0.0;
        let mut last: Option<P2> = None;
        for (t, p) in c.samples() {
            if let Some(q) = last {
                along += q.dist(p);
            }
            points.push((along, t, p));
            last = Some(p);
        }
        Walk { curve: c.clone(), points, closed: c.is_closed() }
    }

    fn length(&self) -> f64 {
        self.points.last().map_or(0.0, |(d, _, _)| *d)
    }

    /// The point `d` along it and the way it runs there, the curve's own.
    fn at(&self, d: f64) -> (P2, P2) {
        let pts = &self.points;
        let k = pts.partition_point(|(s, _, _)| *s < d).clamp(1, pts.len().saturating_sub(1).max(1));
        let (Some(&(s0, t0, a)), Some(&(s1, t1, b))) = (pts.get(k - 1), pts.get(k)) else {
            return (pts.first().map_or(P2(0.0, 0.0), |p| p.2), P2(1.0, 0.0));
        };
        let f = if s1 - s0 > 0.0 { ((d - s0) / (s1 - s0)).clamp(0.0, 1.0) } else { 0.0 };
        let t = t0 + (t1 - t0) * f;
        let way = self.curve.tangent(t);
        let way = if way.length() > 0.0 { way.unit() } else { (b - a).unit() };
        // On the chord where the curve's own point is near it: the chord's point keeps the walk's lengths true.
        let on = self.curve.at(t);
        (if on.dist(a + (b - a) * f) <= crate::curves::FLAT { on } else { a + (b - a) * f }, way)
    }
}

impl Array {
    /// Its items: rows times columns.
    pub fn items(&self) -> usize {
        self.count.saturating_mul(self.rows.max(1))
    }

    /// Whether it turns round an axis that isn't upright.
    fn tilted(&self) -> bool {
        self.axis.is_some_and(|k| k[2].abs() < 1.0 - 1e-9)
    }

    /// From one item to the next along `to`: in plan, and up.
    pub fn step(&self) -> P2 {
        self.to * (1.0 / self.fit.spaces(self.count, false))
    }

    pub fn step_up(&self) -> f64 {
        self.up / self.fit.spaces(self.count, false)
    }

    /// From one row to the next along `to2`.
    pub fn step2(&self) -> P2 {
        self.to2 * (1.0 / self.fit.spaces(self.rows, false))
    }

    pub fn step_up2(&self) -> f64 {
        self.up2 / self.fit.spaces(self.rows, false)
    }

    /// Degrees from one item to the next round the centre.
    pub fn angle_step(&self) -> f64 {
        let whole = (self.angle.abs() - 360.0).abs() < 1e-6;
        self.angle / self.fit.spaces(self.count, whole)
    }

    fn curve(&self) -> Option<Curve> {
        self.path.as_ref().and_then(|f| f.curve().ok())
    }

    /// How far apart along the path.
    pub fn path_step(&self) -> f64 {
        let Some(c) = self.curve() else { return self.spacing };
        let w = Walk::of(&c);
        match self.fit {
            Fit::Second => self.spacing,
            _ => w.length() / self.fit.spaces(self.count, w.closed),
        }
    }

    /// What takes the first item to item `i` (a matrix's row after row).
    pub fn motion(&self, i: usize) -> Rigid {
        let count = self.count.max(1);
        let (col, row) = ((i % count) as f64, (i / count) as f64);
        match self.kind {
            Kind::Linear => Rigid { by: self.step() * col, rise: self.step_up() * col, ..Rigid::NONE },
            Kind::Matrix => {
                Rigid { by: self.step() * col + self.step2() * row, rise: self.step_up() * col + self.step_up2() * row, ..Rigid::NONE }
            }
            Kind::Radial if self.tilted() => {
                let Some(k) = self.axis else { return Rigid::NONE };
                let v = [self.at.0 - self.centre.0, self.at.1 - self.centre.1, self.rise - self.centre_z];
                let w = rodrigues(v, k, self.angle_step() * col);
                Rigid { by: P2(w[0] - v[0], w[1] - v[1]), rise: w[2] - v[2], ..Rigid::NONE }
            }
            Kind::Radial => {
                let down = self.axis.is_some_and(|k| k[2] < 0.0);
                let turn = self.angle_step() * col * if down { -1.0 } else { 1.0 };
                Rigid { about: self.centre, turn, ..Rigid::NONE }
            }
            Kind::Path => {
                let Some(c) = self.curve() else { return Rigid::NONE };
                let w = Walk::of(&c);
                let (p0, t0) = w.at(0.0);
                let (p, t) = w.at(self.path_step() * col);
                let turn = if self.rotate { heading(t) - heading(t0) } else { 0.0 };
                Rigid { by: p - p0, about: p, turn, ..Rigid::NONE }
            }
        }
    }

    /// Item `i`'s place as its layout puts it, worked out.
    pub fn laid(&self, i: usize) -> Place {
        let r = self.motion(i);
        let at = commands::micron(r.map(self.at));
        Place::of(at, round_z(self.rise + r.rise), commands::degrees((self.turn + r.turn).rem_euclid(360.0)))
    }

    /// Every item's place as its layout puts it.
    pub fn laid_out(&self) -> Vec<Place> {
        (0..self.items()).map(|i| self.laid(i)).collect()
    }

    /// Item `i`'s place: as it keeps it ([`Array::places`]), else as its layout puts it.
    pub fn place(&self, i: usize) -> Place {
        match self.places.get(i) {
            Some(p) if self.places.len() == self.items() => *p,
            _ => self.laid(i),
        }
    }

    /// Item `i`'s placement in plan: where its origin goes, and its angle.
    pub fn placement(&self, i: usize) -> (P2, f64) {
        let p = self.place(i);
        (p.at(), p.angle())
    }

    /// Its places in plan moved by `f`, a move or a turn, and `dz` up (an array isn't mirrored: its groups are).
    pub(crate) fn moved(&self, f: &dyn Fn(P2) -> P2, dz: f64) -> Self {
        let mut a = self.clone();
        let o = f(self.at);
        let spin = heading(f(self.at + P2(1000.0, 0.0)) - o);
        a.at = commands::micron(o);
        a.turn = commands::degrees((self.turn + spin).rem_euclid(360.0));
        a.rise = round_z(self.rise + dz);
        a.centre_z = round_z(self.centre_z + dz);
        a.to = commands::micron(f(self.at + self.to) - o);
        a.to2 = commands::micron(f(self.at + self.to2) - o);
        a.centre = commands::micron(f(self.centre));
        if let Some(k) = self.axis.filter(|_| self.tilted()) {
            let h = turned(P2(k[0], k[1]), P2(0.0, 0.0), spin);
            a.axis = Some([h.0, h.1, k[2]]);
        }
        if let Some(c) = self.curve() {
            a.path = Some(Fields::of(&c.map(|q| commands::micron(f(q)))));
        }
        a.places = a.laid_out();
        a
    }

    /// How many items its layout has room for where it has an end: along an open path, round a turn, or along its wall
    /// (`length`, its wall's, for a door's or a window's). None where nothing ends it.
    pub fn most(&self, length: Option<f64>) -> Option<usize> {
        let room = |len: f64, step: f64| -> usize {
            if step <= TOL {
                return MAX_ITEMS;
            }
            ((len + 1e-3) / step).floor().clamp(0.0, MAX_ITEMS as f64) as usize + 1
        };
        match self.kind {
            Kind::Path => {
                let w = Walk::of(&self.curve()?);
                if self.fit != Fit::Second || w.closed && self.spacing * self.count as f64 <= w.length() + 1e-3 {
                    return None;
                }
                Some(room(w.length(), self.path_step()))
            }
            Kind::Radial if self.fit == Fit::Second => {
                let step = self.angle_step().abs();
                // Round a whole turn, the one past the last would stand on the first.
                if step <= 1e-9 {
                    return Some(MAX_ITEMS);
                }
                Some(((360.0 - 1e-6) / step).floor().clamp(0.0, MAX_ITEMS as f64) as usize + 1)
            }
            Kind::Linear | Kind::Matrix if self.host.is_some() => {
                let len = length?;
                let step = self.step().0;
                let first = self.at.0;
                let room_ahead = if step >= 0.0 { len - first } else { first };
                Some(room(room_ahead, step.abs()))
            }
            _ => None,
        }
    }
}

/// Array `id` of `m`, if it is one.
pub fn get(m: &Model, id: Id) -> Option<&Array> {
    match m.elements.get(id) {
        Some(Element::Array(a)) => Some(a),
        _ => None,
    }
}

/// The array item `id` (a group, a door or a window) is in, if any.
pub fn of_group(m: &Model, id: Id) -> Option<Id> {
    let g = m.elements.guid(id)?;
    m.lookup().referrers(&g).find(|r| get(m, *r).is_some_and(|a| a.members.contains(&g)))
}

/// The array `id` names: an array, or one of its items.
pub fn named(m: &Model, id: Id) -> Option<Id> {
    match m.elements.get(id) {
        Some(Element::Array(_)) => Some(id),
        _ => of_group(m, id),
    }
}

/// The opening `e` is, if it is a door or a window: it and whether it's a door.
fn opening(e: &Element) -> Option<(&Opening, bool)> {
    match e {
        Element::Door(o) => Some((o, true)),
        Element::Window(o) => Some((o, false)),
        _ => None,
    }
}

/// Array `a`'s rules: its layout's ([`layout`]), its places one for each item, and its items groups of its type (or doors
/// or windows of its wall), each in no other array.
pub fn check(m: &Model, id: Id, a: &Array, items: &mut BTreeMap<Guid, Id>) -> Result<(), String> {
    let who = format!("array {id}");
    if a.fit == Fit::Between {
        return Err(format!("{who}: `between` spaces a family's 3D parts; an array of the project's fits second, last or last_space"));
    }
    layout(a).map_err(|e| format!("{who}: {e}"))?;
    if a.places.len() != a.items() {
        return Err(format!("{who}: it keeps {} places for {} items", a.places.len(), a.items()));
    }
    if let Some(bad) = a.places.iter().position(|p| !p.sound()) {
        return Err(format!("{who}: its item {bad}'s place is out of range"));
    }
    let mut door: Option<bool> = None;
    match a.host {
        Some(h) => {
            if m.wall(h).is_none() {
                return Err(format!("{who}: its wall {} is gone", m.shown(h)));
            }
        }
        None => {
            let kind = if a.detail { GroupKind::Detail } else { GroupKind::Model };
            if !groups::types(m, kind).contains_key(&a.group_type) {
                return Err(format!("{who}: there's no {} group `{}`", kind.name(), a.group_type));
            }
        }
    }
    for g in a.members.iter().filter(|g| !g.is_nil()) {
        let i = m.elements.id(*g).ok_or_else(|| format!("{who}: its item {g} is gone"))?;
        let e = m.elements.get(i);
        let ok = match a.host {
            Some(h) => e.and_then(opening).is_some_and(|(o, d)| o.host == h && *door.get_or_insert(d) == d),
            None => {
                let kind = if a.detail { GroupKind::Detail } else { GroupKind::Model };
                e.and_then(instance).is_some_and(|x| x.kind == kind && x.type_name == a.group_type)
            }
        };
        if !ok {
            return Err(match a.host {
                Some(h) => {
                    format!("{who}: its item {i} isn't a {} of wall {}", if door == Some(false) { "window" } else { "door" }, m.shown(h))
                }
                None => format!("{who}: its item {i} isn't a {} group `{}`", if a.detail { "detail" } else { "model" }, a.group_type),
            });
        }
        if let Some(other) = items.insert(*g, id) {
            return Err(format!("{who}: its item {i} is array {other}'s too"));
        }
    }
    Ok(())
}

/// Array `a`'s layout: its numbers in range and its kind's fields given, its items standing apart and within its path or
/// its turn.
pub fn layout(a: &Array) -> Result<(), String> {
    if !(2..=MAX_ITEMS).contains(&a.count) || !(1..=MAX_ITEMS).contains(&a.rows) || a.items() > MAX_ITEMS {
        return Err(format!("{} × {} items; an array holds 2 to {MAX_ITEMS}", a.count, a.rows));
    }
    if a.kind != Kind::Matrix && a.rows != 1 {
        return Err("only a matrix has rows".into());
    }
    if a.members.len() != a.items() {
        return Err(format!("it lists {} items for {}", a.members.len(), a.items()));
    }
    let fine = |p: P2| p.is_finite() && p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD;
    let fine_z = |z: f64| z.is_finite() && z.abs() <= MAX_COORD;
    if ![a.at, a.to, a.to2, a.centre].into_iter().all(fine) || ![a.up, a.up2, a.centre_z, a.rise, a.turn, a.spacing].into_iter().all(fine_z)
    {
        return Err("a point is out of range".into());
    }
    if a.host.is_some() {
        if !matches!(a.kind, Kind::Linear | Kind::Matrix) {
            return Err("a door's or a window's array runs along its wall: it is linear or a matrix".into());
        }
        if [a.at.1, a.to.1, a.to2.1].iter().any(|y| y.abs() > TOL) || a.turn != 0.0 {
            return Err("a door's or a window's array is along its wall and up it: its y and its turn are nothing".into());
        }
    }
    let step = |v: P2, up: f64| (v.0, v.1, up);
    match a.kind {
        Kind::Linear | Kind::Matrix if a.to.length().hypot(a.up) <= TOL => return Err("its items are no distance apart".into()),
        Kind::Matrix if a.rows > 1 => {
            let (u, v) = (step(a.to, a.up), step(a.to2, a.up2));
            let n = len3([u.0, u.1, u.2]) * len3([v.0, v.1, v.2]);
            if n <= TOL || len3(cross3([u.0, u.1, u.2], [v.0, v.1, v.2])) / n < 1e-6 {
                return Err("its rows run the way its columns do: give `to2` across `to`".into());
            }
        }
        Kind::Radial => {
            if !(a.angle.is_finite() && a.angle.abs() > 1e-6 && a.angle.abs() <= 360.0 + 1e-6) {
                return Err(format!("its angle {} isn't from 0 to 360 degrees either way", a.angle));
            }
            if let Some(k) = a.axis {
                if !k.iter().all(|v| v.is_finite()) || (len3(k) - 1.0).abs() > 1e-6 {
                    return Err("its `axis` is a unit vector [x, y, z]".into());
                }
                if a.tilted() {
                    let v = [a.at.0 - a.centre.0, a.at.1 - a.centre.1, a.rise - a.centre_z];
                    if len3(cross3(v, k)) <= TOL {
                        return Err("its first item stands on its axis, where every item would stand: put the centre off it".into());
                    }
                }
            }
            if let Some(n) = a.most(None).filter(|n| *n < a.count) {
                return Err(format!(
                    "{} items {:.2}° apart go round past a whole turn: {n} fit; give `count` {n}, or `fit` last to spread {} round it",
                    a.count,
                    a.angle_step().abs(),
                    a.count
                ));
            }
        }
        Kind::Path => {
            let c = a.curve().ok_or("its path is no line")?;
            c.sound("its path")?;
            let w = Walk::of(&c);
            if w.length() <= TOL {
                return Err("its path has no length".into());
            }
            let step = a.path_step();
            if !(step.is_finite() && step > TOL) {
                return Err("its items are no distance apart along the path".into());
            }
            let reach = step * (a.count - 1) as f64;
            if reach > w.length() + 1e-3 {
                let fit = a.most(None).unwrap_or(1);
                return Err(format!(
                    "{} items {step:.1} mm apart run {:.1} mm past the end of its path, {:.1} mm long: {fit} fit; give `count` {fit}, \
                     a `spacing` of {:.1} mm or less, or `fit` last to spread {} along it",
                    a.count,
                    reach - w.length(),
                    w.length(),
                    w.length() / (a.count - 1) as f64,
                    a.count
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

/// A door's or a window's array laid out in its wall: each item within the wall's length, as `Model::check` holds an
/// opening, else an error saying how many fit.
fn in_wall(m: &Model, a: &Array, width: f64) -> Result<(), String> {
    let Some(w) = a.host.and_then(|h| m.wall(h)) else { return Ok(()) };
    let len = Axis::of(w).length();
    let half = width / 2.0;
    let bad = (0..a.items()).map(|i| a.laid(i)).find(|p| p.at().0 - half < -TOL || p.at().0 + half > len + TOL);
    if let Some(p) = bad {
        let room = len - width;
        let most = a.most(Some(room + half)).unwrap_or(1).min(a.count);
        return Err(format!(
            "its items run past the end of the wall, {len:.0} mm long: one would stand at {:.0} mm along it; {most} fit along it \
             at that spacing, or give a spacing of at most {:.0} mm",
            p.at().0,
            (room / (a.count - 1) as f64).max(0.0)
        ));
    }
    if (0..a.items()).any(|i| a.laid(i).z() < -TOL) {
        return Err("its items would go under the wall's base: give its rows a way up".into());
    }
    Ok(())
}

/// What `array` and `edit_array` read of a layout: the kind's fields, given or kept.
#[derive(Default)]
struct Given {
    count: Option<usize>,
    rows: Option<usize>,
    fit: Option<Fit>,
    to: Option<(P2, f64)>,
    to2: Option<(P2, f64)>,
    centre: Option<(P2, Option<f64>)>,
    axis: Option<[f64; 3]>,
    angle: Option<f64>,
    path: Option<Fields>,
    spacing: Option<f64>,
    rotate: Option<bool>,
}

fn whole(c: &str, p: &Value, key: &str) -> Result<Option<usize>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= MAX_ITEMS)
            .map(Some)
            .ok_or_else(|| bad(c, format!("`{key}` is a whole number of items up to {MAX_ITEMS}, not {v}"))),
    }
}

/// `[x, y]` or `[x, y, z]` at `key`, each finite and in range: the plan part and the height (none for two numbers).
fn vector(c: &str, p: &Value, key: &str) -> Result<Option<(P2, Option<f64>)>, String> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let nums: Option<Vec<f64>> = v.as_array().and_then(|a| a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>());
    let ok = |x: &f64| x.is_finite() && x.abs() <= MAX_COORD;
    match nums.as_deref() {
        Some(&[x, y]) if ok(&x) && ok(&y) => Ok(Some((P2(x, y), None))),
        Some(&[x, y, z]) if [x, y, z].iter().all(ok) => Ok(Some((P2(x, y), Some(z)))),
        _ => Err(bad(c, format!("`{key}` is [x, y] or [x, y, z] in mm, not {v}"))),
    }
}

/// The path `p` gives: its curve's fields (`path`), or the line of an element (`path_of`: a wall, a grid, a reference
/// plane, a detail line of any shape, a beam or another run, a room separator), or of several that meet end to end, joined.
fn path_param(c: &str, m: &Model, p: &Value) -> Result<Option<Fields>, String> {
    if let Some(v) = p.get("path").filter(|v| !v.is_null()) {
        let f: Fields = serde_json::from_value(v.clone()).map_err(|e| bad(c, format!("`path`: {e}")))?;
        let curve = f.curve().map_err(|e| bad(c, format!("`path`: {e}")))?;
        curve.sound(c).map_err(|e| bad(c, format!("`path`: {e}")))?;
        return Ok(Some(Fields::of(&curve)));
    }
    let Some(v) = p.get("path_of").filter(|v| !v.is_null()) else { return Ok(None) };
    let list: Vec<Value> = match v {
        Value::Array(a) if a.is_empty() => return Err(bad(c, "`path_of` names at least one line")),
        Value::Array(a) if a.len() > crate::model::MAX_POINTS => return Err(bad(c, "`path_of` names too many lines")),
        Value::Array(a) => a.clone(),
        v => vec![v.clone()],
    };
    let mut curves = Vec::with_capacity(list.len());
    for v in &list {
        let id = element_id(c, m, v)?;
        let curve = line_of(m, id).ok_or_else(|| {
            bad(
                c,
                format!(
                    "`path_of` {id} has no line to follow: give a wall, a grid, a reference plane, a detail line (a line, a polyline, \
                     an arc or a spline), a beam or a run"
                ),
            )
        })?;
        curves.push(curve);
    }
    let curve = match curves.as_slice() {
        [one] => one.clone(),
        _ => crate::curves::join(&curves).ok_or_else(|| {
            bad(c, "`path_of`'s lines don't meet end to end in one chain: give lines and arcs that do, or one line (a spline goes alone)")
        })?,
    };
    curve.sound(c).map_err(|e| bad(c, format!("`path_of`: {e}")))?;
    Ok(Some(Fields::of(&curve)))
}

/// The line element `id` runs along, if it has one an array may follow.
pub fn line_of(m: &Model, id: Id) -> Option<Curve> {
    match m.elements.get(id)? {
        Element::Wall(w) => Some(Curve::arc(w.start, w.end, w.arc)),
        Element::Grid(g) => Some(Curve::line(g.start, g.end)),
        Element::RefPlane(r) => Some(Curve::line(P2(r.start[0], r.start[1]), P2(r.end[0], r.end[1]))),
        Element::RoomSeparator(r) => Some(Curve::line(r.start, r.end)),
        Element::PropertyLine(_) => None,
        Element::DetailLine(l) => Some(l.curve.clone()),
        e => m.run_of(id).filter(|_| !matches!(e, Element::Level(_))).map(|r| Curve::line(r.start, r.end)),
    }
}

fn given(c: &str, m: &Model, p: &Value) -> Result<Given, String> {
    let fit = string(c, p, "fit")?.map(|s| Fit::named(c, &s)).transpose()?;
    let spacing = num(c, p, "spacing")?;
    if spacing.is_some_and(|s| s <= TOL) {
        return Err(bad(c, "`spacing` is above 0 mm"));
    }
    let angle = num(c, p, "angle")?;
    if angle.is_some_and(|a| a.abs() > 360.0 + 1e-6) {
        return Err(bad(c, "`angle` is from -360 to 360 degrees"));
    }
    let axis = match vector(c, p, "axis")? {
        None => None,
        Some((v, Some(z))) => {
            let n = v.length().hypot(z);
            if n <= 1e-9 {
                return Err(bad(c, "`axis` [x, y, z] is a direction: it can't be nothing"));
            }
            let k = [v.0 / n, v.1 / n, z / n];
            // Upright either way is the plan's own turn.
            Some(if k[2].abs() >= 1.0 - 1e-9 { [0.0, 0.0, k[2].signum()] } else { k })
        }
        Some((_, None)) => return Err(bad(c, "`axis` is a direction [x, y, z]")),
    };
    let rotate = if p.get("rotate").is_some_and(|v| !v.is_null()) { Some(flag(c, p, "rotate")?) } else { None };
    let flat = |v: Option<(P2, Option<f64>)>| v.map(|(p, z)| (p, z.unwrap_or(0.0)));
    let centre = match vector(c, p, "centre")? {
        Some(v) => Some(v),
        None => vector(c, p, "about")?,
    };
    Ok(Given {
        count: whole(c, p, "count")?,
        rows: whole(c, p, "rows")?,
        fit,
        to: flat(vector(c, p, "to")?),
        to2: flat(vector(c, p, "to2")?),
        centre,
        axis,
        angle,
        path: path_param(c, m, p)?,
        spacing,
        rotate,
    })
}

impl Given {
    /// `a` with what was given.
    fn onto(self, a: &mut Array) {
        if let Some(n) = self.count {
            a.count = n;
        }
        if let Some(n) = self.rows {
            a.rows = n;
        }
        if let Some(f) = self.fit {
            a.fit = f;
        }
        if let Some((v, z)) = self.to {
            (a.to, a.up) = (v, z);
        }
        if let Some((v, z)) = self.to2 {
            (a.to2, a.up2) = (v, z);
        }
        if let Some((v, z)) = self.centre {
            a.centre = v;
            if let Some(z) = z {
                a.centre_z = z;
            }
        }
        if let Some(k) = self.axis {
            a.axis = (k != [0.0, 0.0, 1.0]).then_some(k);
        }
        if let Some(v) = self.angle {
            a.angle = v;
        }
        if let Some(v) = self.path {
            a.path = Some(v);
        }
        if let Some(v) = self.spacing {
            a.spacing = v;
        }
        if let Some(v) = self.rotate {
            a.rotate = v;
        }
    }
}

/// Plan vector `v` from the point `from` mm along wall axis `ax`: how far along it, as a door's offset counts.
fn along(ax: &Axis, from: f64, v: P2) -> f64 {
    let p = ax.at(from, 0.0) + v;
    match ax.arc() {
        Some(_) => ax.project(p).0 - from,
        None => (p - ax.at(0.0, 0.0)).dot(ax.tangent(0.0)) - from,
    }
}

/// What an `array` command would start from: the item the array is of.
#[derive(Clone, Debug)]
enum First {
    /// A group selected alone.
    Group(Id),
    /// A door or a window alone, arrayed along its wall.
    Opening(Id),
    /// Anything else: grouped first (with `group`), or copied as it is.
    Selection,
}

/// An `array` command worked out: the array laid out, what it starts from, and what to make.
struct Planned {
    a: Array,
    ids: Vec<Id>,
    first: First,
    grouped: bool,
}

const ARRAY_KEYS: &[&str] = &[
    "ids", "kind", "count", "rows", "fit", "to", "to2", "centre", "about", "axis", "angle", "path", "path_of", "spacing", "rotate", "rise",
    "group", "name",
];

/// What `array` would make of `p` in `m`, worked out without making anything: the array laid out from where the selection
/// starts (a group's origin, a door's or a window's place on its wall, else the selection's middle and its lowest level),
/// checked as `array` checks it. A front end draws its items from it ([`Array::places`], [`shown_motion`]) and, when the
/// items run out of their path, their turn or their wall, asks [`Array::most`] how many fit.
pub fn plan(m: &Model, p: &Value) -> Result<Array, String> {
    planned("array", m, p).map(|x| x.a)
}

fn planned(c: &str, m: &Model, p: &Value) -> Result<Planned, String> {
    only(c, p, ARRAY_KEYS)?;
    let ids = ids_param(c, m, p)?;
    if ids.is_empty() {
        return Err(bad(c, "`ids`: the elements to array"));
    }
    let elevate = matches!(string(c, p, "kind")?.as_deref(), Some("elevate"));
    let kind = match string(c, p, "kind")?.as_deref() {
        None | Some("linear") | Some("elevate") => Kind::Linear,
        Some("radial") => Kind::Radial,
        Some("matrix") => Kind::Matrix,
        Some("path") => Kind::Path,
        Some(k) => return Err(bad(c, format!("`kind` is linear, radial, matrix, path or elevate, not `{k}`"))),
    };
    let grouped = if p.get("group").is_some_and(|v| !v.is_null()) { flag(c, p, "group")? } else { true };
    let rise = num(c, p, "rise")?;
    if rise.is_some_and(|r| r.abs() > MAX_COORD) {
        return Err(bad(c, "`rise` is out of range"));
    }
    let g = given(c, m, p)?;
    let mut a = Array { kind, count: g.count.unwrap_or(0), rows: 1, ..Array::default() };
    if a.count < 2 {
        return Err(bad(c, "`count`, how many items with the first, is 2 or more"));
    }
    match kind {
        _ if elevate => {
            if rise.unwrap_or(0.0) == 0.0 {
                return Err(bad(c, "`elevate` stacks the copies `rise` mm apart: give `rise`"));
            }
        }
        Kind::Linear if g.to.is_none() => {
            return Err(bad(c, "a linear array needs `to` [dx, dy] or [dx, dy, dz]: how far `fit` says the items reach"));
        }
        Kind::Matrix if g.to.is_none() || (g.rows.unwrap_or(1) > 1 && g.to2.is_none()) => {
            return Err(bad(
                c,
                "a matrix needs `to` [dx, dy(, dz)] along its columns, and `rows` with `to2` [dx, dy(, dz)] along its rows",
            ));
        }
        Kind::Radial if g.angle.is_none() => {
            return Err(bad(c, "a radial array needs `angle` in degrees (and `centre` [x, y], the point it turns round)"));
        }
        Kind::Radial if g.centre.is_none() => return Err(bad(c, "a radial array needs `centre` [x, y], the point it turns round")),
        Kind::Path if g.path.is_none() => {
            return Err(bad(c, "a path array needs `path` (a line's fields) or `path_of` (an element, or lines that meet end to end)"));
        }
        Kind::Path if g.fit.unwrap_or_default() == Fit::Second && g.spacing.is_none() => {
            return Err(bad(c, "a path array with `fit` second needs `spacing`, mm along the path"));
        }
        _ => {}
    }
    if kind != Kind::Matrix && g.rows.is_some_and(|r| r != 1) {
        return Err(bad(c, "only a matrix has `rows`"));
    }
    if g.axis.is_some() && kind != Kind::Radial {
        return Err(bad(c, "only a radial array turns round an `axis`"));
    }
    let centre = g.centre;
    g.onto(&mut a);
    if elevate {
        (a.to, a.up) = (P2(0.0, 0.0), rise.unwrap_or(0.0));
    } else if rise.is_some() {
        return Err(bad(c, "`rise` is elevate's: give a linear array's `to` [dx, dy, dz] to go up as well as along"));
    }
    if a.items() > MAX_ITEMS {
        return Err(bad(c, format!("{} × {} items; an array holds at most {MAX_ITEMS}", a.count, a.rows)));
    }
    // Where it starts, and the height its heights are measured from.
    let lone = match ids.as_slice() {
        [one] => m.elements.get(*one).map(|e| (*one, e)),
        _ => None,
    };
    let (first, base) = match lone {
        Some((id, e)) if opening(e).is_some() => {
            let (o, _) = opening(e).ok_or_else(|| bad(c, "no opening"))?;
            let w = m.wall(o.host).ok_or_else(|| bad(c, format!("{id}'s wall is gone")))?;
            if !matches!(a.kind, Kind::Linear | Kind::Matrix) {
                return Err(bad(c, "a door or a window arrays along its wall and up it: give `kind` linear or matrix (or elevate)"));
            }
            let ax = Axis::of(w);
            a.host = Some(o.host);
            (a.at, a.rise) = (P2(o.offset, 0.0), o.sill);
            a.to = P2(round_z(along(&ax, o.offset, a.to)), 0.0);
            a.to2 = P2(round_z(along(&ax, o.offset, a.to2)), 0.0);
            (First::Opening(id), m.base_z(w))
        }
        Some((id, e)) if instance(e).is_some() => {
            let x = instance(e).ok_or_else(|| bad(c, "no group"))?;
            a.detail = x.kind == GroupKind::Detail;
            a.group_type = x.type_name.to_string();
            (a.at, a.turn, a.rise) = (x.placement.at, x.placement.angle, x.placement.rise);
            let base = match e {
                Element::ModelGroup(g) => m.elevation(g.level),
                _ => 0.0,
            };
            (First::Group(id), base)
        }
        _ => {
            let with = groups::with_members(m, &ids);
            a.at = groups::middle(m, &with).ok_or_else(|| bad(c, "the selection has no place in plan to array from"))?;
            a.detail = grouped && groups::kind_of_all(m, &ids).is_ok_and(|k| k == GroupKind::Detail);
            let base = match groups::commands::lowest_level(m, &ids) {
                Some(l) if !a.detail => m.elevation(l),
                _ => 0.0,
            };
            (First::Selection, base)
        }
    };
    // A centre given in space is the model's height; in plan, at the first's.
    match centre {
        Some((_, Some(z))) => a.centre_z = round_z(z - base),
        _ => a.centre_z = a.rise,
    }
    if a.detail && (a.up != 0.0 || a.up2 != 0.0 || a.tilted()) {
        return Err(bad(c, "a detail group is drawn in its view, flat: its array goes along and across the view, not up out of it"));
    }
    a.members = vec![Guid::default(); a.items()];
    layout(&a).map_err(|e| bad(c, e))?;
    if let First::Opening(id) = first {
        let width = m.elements.get(id).and_then(|e| m.opening_dims(e).ok()).map_or(0.0, |t| t.width);
        in_wall(m, &a, width).map_err(|e| bad(c, e))?;
    }
    a.places = a.laid_out();
    Ok(Planned { a, ids, first, grouped })
}

/// `array`: the selection copied into an array of `count` items (rows of them, for a matrix).
pub(crate) fn array(s: &mut Session, p: &Value) -> R {
    let c = "array";
    let Planned { mut a, ids, first, grouped } = planned(c, &s.model, p)?;
    let m = &s.model;
    let taken = groups::with_members(m, &ids);
    let made = taken.len().saturating_mul(a.items() - 1);
    if made > MAX_MADE {
        return Err(bad(c, format!("that makes {made} elements; one array makes at most {MAX_MADE}")));
    }
    if let First::Opening(id) = first {
        let e = m.elements.get(id).cloned().ok_or_else(|| bad(c, format!("no element {id}")))?;
        if !grouped {
            let made = openings(s, &e, &a, &(1..a.items()).collect::<Vec<_>>());
            return Ok(json!({"ids": made.into_iter().map(|(_, id)| id).collect::<Vec<_>>()}));
        }
        if let Some(other) = of_group(m, id) {
            return Err(bad(c, format!("{id} is an item of array {other} already: change that one with `edit_array`")));
        }
        a.members[0] = m.guid(id);
        let array = s.model_mut().insert(Element::Array(a));
        let fill: Vec<usize> = (1..get(&s.model, array).map_or(0, Array::items)).collect();
        arrange(c, s, array, &fill)?;
        let items: Vec<Id> =
            get(&s.model, array).map(|a| a.members.iter().filter_map(|g| s.model.elements.id(*g)).collect()).unwrap_or_default();
        return Ok(json!({"id": array, "items": items}));
    }
    if !grouped {
        return copies(c, s, &ids, &a);
    }
    // Item 0: the group selected, or a group made of the selection.
    let first = match first {
        First::Group(id) => id,
        _ => {
            let mut q = json!({"ids": ids});
            if let Some(n) = string(c, p, "name")? {
                q["name"] = json!(n);
            }
            let r = groups::commands::create_group(s, &q).map_err(|e| bad(c, e.trim_start_matches("create_group: ")))?;
            r["id"].as_u64().ok_or_else(|| bad(c, "the selection made no group"))?
        }
    };
    if let Some(other) = of_group(&s.model, first) {
        return Err(bad(c, format!("group {first} is an item of array {other} already: change that one with `edit_array`")));
    }
    let m = &s.model;
    let Some(inst) = m.elements.get(first).and_then(instance) else { return Err(bad(c, format!("{first} is no group"))) };
    // Where the group made stands: its origin, which the plan took as the selection's middle.
    let (at, turn, rise) = (inst.placement.at, inst.placement.angle, inst.placement.rise);
    if a.at.dist(at) > 1e-6 || a.turn != turn || a.rise != rise {
        let dz = rise - a.rise;
        (a.at, a.turn, a.rise) = (at, turn, rise);
        a.centre_z = round_z(a.centre_z + dz);
    }
    a.detail = inst.kind == GroupKind::Detail;
    a.group_type = inst.type_name.to_string();
    a.members = vec![Guid::default(); a.items()];
    a.members[0] = m.guid(first);
    layout(&a).map_err(|e| bad(c, e))?;
    a.places = a.laid_out();
    let id = s.model_mut().insert(Element::Array(a));
    let fill: Vec<usize> = (1..get(&s.model, id).map_or(0, Array::items)).collect();
    arrange(c, s, id, &fill)?;
    let groups: Vec<Id> = get(&s.model, id).map(|a| a.members.iter().filter_map(|g| s.model.elements.id(*g)).collect()).unwrap_or_default();
    Ok(json!({"id": id, "groups": groups, "type": get(&s.model, id).map(|a| a.group_type.clone())}))
}

/// Whether `centre` (or `about`) was given in plan, as two numbers.
fn g_centre_flat(p: &Value) -> bool {
    let v = p.get("centre").filter(|v| !v.is_null()).or_else(|| p.get("about"));
    v.and_then(Value::as_array).is_some_and(|a| a.len() == 2)
}

/// What takes item 0 of array `a` of `m` to item `i` in plan and up, as a front end draws it: its layout's motion
/// ([`Array::motion`]), or for a door's or a window's along its wall, from one point of the wall to the other, turned as the
/// wall turns there.
pub fn shown_motion(m: &Model, a: &Array, i: usize) -> Rigid {
    let Some(w) = a.host.and_then(|h| m.wall(h)) else {
        let (p0, pi) = (a.place(0), a.place(i));
        let r = a.motion(i);
        // As kept: the places are what it stands at, its motion how it got there.
        return Rigid { rise: pi.z() - p0.z(), ..r };
    };
    let ax = Axis::of(w);
    let (p0, pi) = (a.place(0), a.place(i));
    let (q0, qi) = (ax.at(p0.at().0, 0.0), ax.at(pi.at().0, 0.0));
    let turn = heading(ax.tangent(pi.at().0)) - heading(ax.tangent(p0.at().0));
    Rigid { by: qi - q0, rise: pi.z() - p0.z(), about: qi, turn }
}

/// The boxes round model elements `ids` of `m` in space (the members of the groups among them too), each its lowest and
/// highest corner: what a front end draws an array's items with in a section or a 3D view before they're made.
pub fn boxes(m: &Model, ids: &[Id]) -> Vec<([f64; 3], [f64; 3])> {
    let with: BTreeSet<Id> = groups::with_members(m, ids).into_iter().collect();
    let Some(solids) = crate::view3d::solids_among_cancellable(m, Some(&with), &|| false) else { return Vec::new() };
    let mut out: BTreeMap<Id, ([f64; 3], [f64; 3])> = BTreeMap::new();
    for s in &solids {
        let (lo, hi) = out.entry(s.owner()).or_insert(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]));
        for q in s.corners() {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k]));
            }
        }
    }
    out.into_values().filter(|(lo, hi)| lo.iter().chain(hi).all(|v| v.is_finite())).collect()
}

/// Copies of opening `e` at array `a`'s places `at`, each with a mark of its own: their places and ids.
fn openings(s: &mut Session, e: &Element, a: &Array, at: &[usize]) -> Vec<(usize, Id)> {
    let door = matches!(e, Element::Door(_));
    let mut taken: Vec<String> = s
        .model
        .elements
        .values()
        .filter_map(|x| match (x, door) {
            (Element::Door(o), true) | (Element::Window(o), false) => Some(o.mark.clone()),
            _ => None,
        })
        .collect();
    let mut out = Vec::with_capacity(at.len());
    for &i in at {
        let place = a.place(i);
        let mut copy = e.clone();
        if let Element::Door(o) | Element::Window(o) = &mut copy {
            o.offset = round_z(place.at().0);
            o.sill = place.z();
            o.mark = if o.mark.is_empty() { String::new() } else { commands::next_number(taken.iter().map(String::as_str)) };
            taken.push(o.mark.clone());
        }
        out.push((i, s.model_mut().insert(copy)));
    }
    out
}

/// The copies of an array without groups: each item's, plain elements on their own.
fn copies(c: &str, s: &mut Session, ids: &[Id], a: &Array) -> R {
    let mut made: Vec<Value> = Vec::new();
    for i in 1..a.items() {
        let r = a.motion(i);
        let map = move |q: P2| commands::micron(r.map(q));
        let slide = (r.turn == 0.0).then_some(r.by);
        let out = commands::duplicate(c, s, ids, &Motion { map: &map, slide, mirror: false })?;
        let new: Vec<Id> = out["ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        commands::lift(c, s, &new, round_z(r.rise))?;
        made.extend(new.into_iter().map(|id| json!(id)));
    }
    Ok(json!({"ids": made}))
}

/// Array `id`'s items set to its places, and those at `fill` (empty places) made: each group (or opening) set to its place,
/// a new one made from a live item as its template.
fn arrange(c: &str, s: &mut Session, id: Id, fill: &[usize]) -> Result<(), String> {
    let Some(a) = get(&s.model, id).cloned() else { return Ok(()) };
    let template = a.members.iter().find_map(|g| s.model.elements.id(*g)).and_then(|i| s.model.elements.get(i).cloned());
    let Some(template) = template else { return Ok(()) };
    let mut members = a.members.clone();
    for (i, g) in a.members.iter().enumerate() {
        let place = a.place(i);
        let (at, angle, z) = (place.at(), place.angle(), place.z());
        if g.is_nil() {
            continue;
        }
        let Some(gid) = s.model.elements.id(*g) else { continue };
        let stands = s.model.elements.get(gid).and_then(|e| standing(e, a.host.is_some()));
        if stands.is_some_and(|p| p.at().dist(at) <= 1e-6 && (p.angle() - angle).abs() <= 1e-9 && (p.z() - z).abs() <= 1e-6) {
            continue;
        }
        // A group placed anew is placed again from its type by `groups::keep`, which runs next.
        match s.model_mut().elements.get_mut(gid) {
            Some(Element::ModelGroup(m)) => (m.at, m.angle, m.offset) = (at, angle, z),
            Some(Element::DetailGroup(d)) => (d.at, d.angle) = (at, angle),
            Some(Element::Door(o) | Element::Window(o)) => (o.offset, o.sill) = (round_z(at.0), z),
            _ => {}
        }
    }
    let empty: Vec<usize> = fill.iter().copied().filter(|i| members.get(*i).is_some_and(Guid::is_nil)).collect();
    if a.host.is_some() {
        for (i, made) in openings(s, &template, &a, &empty) {
            members[i] = s.model.guid(made);
        }
    } else {
        for i in empty {
            let place = a.place(i);
            let (at, angle, z) = (place.at(), place.angle(), place.z());
            let e = match &template {
                Element::ModelGroup(t) => {
                    Element::ModelGroup(ModelGroup { at, angle, offset: z, members: Vec::new(), levels: Vec::new(), ..t.clone() })
                }
                Element::DetailGroup(t) => Element::DetailGroup(DetailGroup { at, angle, members: Vec::new(), ..t.clone() }),
                _ => continue,
            };
            let gid = s.model_mut().insert(e);
            let gone = groups::regenerate(s.model_mut(), gid).map_err(|e| bad(c, e))?;
            let ids: Vec<Id> = gone.iter().filter_map(|g| s.model.elements.id(*g)).collect();
            if !ids.is_empty() {
                commands::delete_ids(s, &ids)?;
            }
            members[i] = s.model.guid(gid);
        }
    }
    if let Some(Element::Array(a)) = s.model_mut().elements.get_mut(id) {
        a.members = members;
    }
    Ok(())
}

/// Where item `e` stands, as an array's place says it: a group's origin, height and angle; a door's or a window's offset
/// and sill (`hosted`).
fn standing(e: &Element, hosted: bool) -> Option<Place> {
    if hosted {
        return opening(e).map(|(o, _)| Place::of(P2(o.offset, 0.0), o.sill, 0.0));
    }
    instance(e).map(|x| Place::of(x.placement.at, x.placement.rise, x.placement.angle))
}

/// `edit_array`: a new count, rows, spacing, angle, path or fit for the array `id` names (it or one of its items), items
/// added or deleted to suit; or `dissolve`, the array gone and its items left as they are.
pub(crate) fn edit_array(s: &mut Session, p: &Value) -> R {
    let c = "edit_array";
    only(
        c,
        p,
        &[
            "id", "count", "rows", "fit", "to", "to2", "centre", "about", "axis", "angle", "path", "path_of", "spacing", "rotate",
            "dissolve",
        ],
    )?;
    let m = &s.model;
    let given_id = element_id(c, m, p.get("id").ok_or_else(|| bad(c, "`id`: the array, or one of its items"))?)?;
    let id = named(m, given_id).ok_or_else(|| bad(c, format!("{given_id} is no array, nor one of an array's items")))?;
    let Some(old) = get(m, id).cloned() else { return Err(bad(c, format!("no array {id}"))) };
    if flag(c, p, "dissolve")? {
        let items: Vec<Id> = old.members.iter().filter_map(|g| m.elements.id(*g)).collect();
        s.model_mut().elements.remove(id);
        return Ok(json!({"dissolved": id, "groups": items}));
    }
    let g = given(c, m, p)?;
    if old.kind != Kind::Matrix && g.rows.is_some_and(|r| r != 1) {
        return Err(bad(c, "only a matrix has `rows`"));
    }
    if g.axis.is_some() && old.kind != Kind::Radial {
        return Err(bad(c, "only a radial array turns round an `axis`"));
    }
    if g.count.is_some_and(|n| n < 2) {
        return Err(bad(c, "`count` is 2 or more: to leave one, delete the others or `dissolve` the array"));
    }
    if old.host.is_some() && (g.path.is_some() || g.centre.is_some() || g.angle.is_some()) {
        return Err(bad(c, "a door's or a window's array runs along its wall: it has no path, centre or angle"));
    }
    let mut a = old.clone();
    let centre_flat = g_centre_flat(p);
    let centre_z = g.centre.and_then(|(_, z)| z);
    let (to_given, to2_given) = (g.to.is_some(), g.to2.is_some());
    g.onto(&mut a);
    // A centre's height given is the model's: measured as the items' are, from their level or their wall's base.
    if let Some(z) = centre_z {
        let base = point3(m, &old, Place::of(P2(0.0, 0.0), 0.0, 0.0))[2];
        a.centre_z = round_z(z - base);
    } else if centre_flat {
        a.centre_z = a.rise;
    }
    // A door's or a window's `to` given in plan: how far along its wall.
    if let Some(ax) = a.host.and_then(|h| m.wall(h)).map(Axis::of) {
        if to_given {
            a.to = P2(round_z(along(&ax, a.at.0, a.to)), 0.0);
        }
        if to2_given {
            a.to2 = P2(round_z(along(&ax, a.at.0, a.to2)), 0.0);
        }
    }
    if a.detail && (a.up != 0.0 || a.up2 != 0.0 || a.tilted()) {
        return Err(bad(c, "a detail group is drawn in its view, flat: its array goes along and across the view, not up out of it"));
    }
    if a.items() > MAX_ITEMS {
        return Err(bad(c, format!("{} × {} items; an array holds at most {MAX_ITEMS}", a.count, a.rows)));
    }
    // Each place kept where it is by its column and row; the new ones filled, those past the end deleted.
    let mut members = vec![Guid::default(); a.items()];
    let mut fill = Vec::new();
    let mut dropped = Vec::new();
    for row in 0..a.rows.max(old.rows) {
        for col in 0..a.count.max(old.count) {
            let was = (col < old.count && row < old.rows).then(|| old.members.get(row * old.count + col).copied()).flatten();
            let now = (col < a.count && row < a.rows).then_some(row * a.count + col);
            match (was, now) {
                (Some(g), Some(i)) => members[i] = g,
                (None, Some(i)) => fill.push(i),
                (Some(g), None) if !g.is_nil() => dropped.extend(s.model.elements.id(g)),
                _ => {}
            }
        }
    }
    a.members = members;
    layout(&a).map_err(|e| bad(c, e))?;
    if a.host.is_some() {
        let first = old.members.iter().find_map(|g| m.elements.id(*g)).and_then(|i| m.elements.get(i));
        let width = first.and_then(|e| m.opening_dims(e).ok()).map_or(0.0, |t| t.width);
        in_wall(m, &a, width).map_err(|e| bad(c, e))?;
    }
    a.places = a.laid_out();
    let per = match a.host {
        Some(_) => 1,
        None => old.members.iter().find_map(|g| m.elements.id(*g)).map_or(1, |i| groups::members(m, i).len().max(1)),
    };
    if per.saturating_mul(fill.len()) > MAX_MADE {
        return Err(bad(c, format!("that makes {} elements; one array makes at most {MAX_MADE}", per * fill.len())));
    }
    if let Some(e) = s.model_mut().elements.get_mut(id) {
        *e = Element::Array(a);
    }
    if !dropped.is_empty() {
        let with = groups::with_members(&s.model, &dropped);
        commands::delete_ids(s, &with)?;
    }
    arrange(c, s, id, &fill)?;
    let a = get(&s.model, id).cloned().unwrap_or_default();
    let items: Vec<Id> = a.members.iter().filter_map(|g| s.model.elements.id(*g)).collect();
    Ok(json!({"id": id, "count": a.count, "rows": a.rows, "groups": items, "deleted": dropped}))
}

/// What refuses a command that moves an array's items apart from it.
pub const APART: &str = "an array's items stand as it lays them out";

/// After every command: each array the command touched held to its items, before groups are held to their types. Items
/// gone (deleted, ungrouped, given another type, moved to another wall) leave their places empty, and an array of fewer
/// than two goes; the array changed (moved, edited) places its items again; its items moved together move it, one item of
/// a linear array or a matrix moved respaces the rest; a door or a window changed in itself (its type, its size, a flip)
/// changes every item; anything else that moves an item is refused.
pub fn keep(s: &mut Session, before: &Model) -> Result<(), String> {
    let (now_any, was_any) = (s.model.lookup().rare("array").next().is_some(), before.lookup().rare("array").next().is_some());
    if !now_any && !was_any {
        return Ok(());
    }
    for id in touched(&s.model, before) {
        hold(s, before, id)?;
    }
    Ok(())
}

/// The arrays `before` → `m` may have touched: those changed, and those of the items that changed.
fn touched(m: &Model, before: &Model) -> Vec<Id> {
    let look = m.lookup();
    let Changed::Ids(changed) = m.changed_since(before) else { return look.rare("array").collect() };
    let was = before.lookup();
    let mut out = BTreeSet::new();
    for &id in &changed {
        if get(m, id).is_some() {
            out.insert(id);
            continue;
        }
        let guids = [m.elements.guid(id), before.elements.guid(id)];
        for g in guids.into_iter().flatten() {
            out.extend(look.referrers(&g).filter(|r| get(m, *r).is_some()));
            out.extend(was.referrers(&g).filter(|r| get(before, *r).is_some() && get(m, *r).is_some()));
        }
    }
    out.into_iter().collect()
}

/// What a door or a window is apart from where it stands and what it's called: what an array keeps alike in its items.
fn likeness(o: &Opening) -> Opening {
    Opening { offset: 0.0, sill: 0.0, mark: String::new(), ..o.clone() }
}

/// Array `id` held to its items after a command (see [`keep`]).
fn hold(s: &mut Session, before: &Model, id: Id) -> Result<(), String> {
    let c = "array";
    let m = &s.model;
    let Some(mut a) = get(m, id).cloned() else { return Ok(()) };
    let kind = if a.detail { GroupKind::Detail } else { GroupKind::Model };
    let first_door = a.members.iter().find_map(|g| before.elements.get(*g).and_then(opening)).map(|(_, d)| d);
    // Places whose items went, or are of another type, wall or category now.
    for g in &mut a.members {
        let e = m.elements.id(*g).and_then(|i| m.elements.get(i));
        let live = match a.host {
            Some(h) => e.and_then(opening).is_some_and(|(o, d)| o.host == h && first_door.is_none_or(|f| f == d)),
            None => e.and_then(instance).is_some_and(|x| x.kind == kind && x.type_name == a.group_type),
        };
        if !live {
            *g = Guid::default();
        }
    }
    let live: Vec<(usize, Id)> = a.members.iter().enumerate().filter_map(|(i, g)| Some((i, m.elements.id(*g)?))).collect();
    if live.len() < 2 {
        s.model_mut().elements.remove(id);
        return Ok(());
    }
    let was = get(before, id);
    let edited = was.is_none_or(|w| {
        let mut w = w.clone();
        w.members.clone_from(&a.members);
        w.places.clone_from(&a.places);
        w != a
    });
    // Its places as they were laid out, against the layout itself: a file's or a command's places that don't match it are
    // laid out again.
    if edited || a.places.len() != a.items() {
        a.places = a.laid_out();
    } else {
        // Where its items stand against where it keeps them.
        let off: Vec<(usize, Place)> = live
            .iter()
            .filter_map(|&(i, gid)| {
                let now = m.elements.get(gid).and_then(|e| standing(e, a.host.is_some()))?;
                let want = a.place(i);
                let moved =
                    now.at().dist(want.at()) > 1e-3 || (now.z() - want.z()).abs() > 1e-3 || angle_gap(now.angle(), want.angle()) > 1e-6;
                moved.then_some((i, now))
            })
            .collect();
        let mirrored = a.host.is_none()
            && live.iter().any(|&(_, gid)| {
                let now = m.elements.get(gid).and_then(instance).map(|x| x.placement.mirrored);
                let then = before.elements.get(gid).and_then(instance).map(|x| x.placement.mirrored);
                now.is_some() && then.is_some() && now != then
            });
        if mirrored {
            return Err(bad(
                c,
                format!(
                    "{APART}: mirror array {id}'s groups after `edit_array {{id: {id}, dissolve: true}}`, or mirror its first group and array that again"
                ),
            ));
        }
        if !off.is_empty() {
            a = respaced(&a, &off, live.len()).ok_or_else(|| {
                bad(
                    c,
                    format!(
                        "{APART} (array {id}): move, turn or mirror all its items together, change its count, spacing or angle with `edit_array`, \
                         or take it apart with `edit_array {{id: {id}, dissolve: true}}`"
                    ),
                )
            })?;
            if a.host.is_some() {
                let first = live.first().and_then(|(_, i)| m.elements.get(*i));
                let width = first.and_then(|e| m.opening_dims(e).ok()).map_or(0.0, |t| t.width);
                in_wall(m, &a, width).map_err(|e| bad(c, format!("array {id}: {e}")))?;
            }
        }
    }
    // A door or a window changed in itself: every item made like it, each keeping its place and mark.
    if a.host.is_some() {
        let changed = live.iter().find_map(|&(_, gid)| {
            let (now, _) = m.elements.get(gid).and_then(opening)?;
            let (then, _) = before.elements.get(gid).and_then(opening)?;
            (likeness(now) != likeness(then)).then(|| likeness(now))
        });
        if let Some(like) = changed {
            for &(_, gid) in &live {
                if let Some(Element::Door(o) | Element::Window(o)) = s.model_mut().elements.get_mut(gid)
                    && likeness(o) != like
                {
                    *o = Opening { offset: o.offset, sill: o.sill, mark: std::mem::take(&mut o.mark), ..like.clone() };
                }
            }
        }
    }
    let m = &s.model;
    let changed = get(m, id) != Some(&a);
    if changed && let Some(e) = s.model_mut().elements.get_mut(id) {
        *e = Element::Array(a);
    }
    arrange(c, s, id, &[])
}

fn angle_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Array `a` laid out again to the items at `off` (place, where each stands now): all its `live` items moved and turned as
/// one, or one item of a linear array or a matrix moved; None for anything else.
fn respaced(a: &Array, off: &[(usize, Place)], live: usize) -> Option<Array> {
    // All of them, by one motion: the first's origin, height and turn, which takes every other where it is.
    if off.len() == live {
        let &(i, now) = off.first()?;
        let was = a.place(i);
        let spin = now.angle() - was.angle();
        let (was_at, at) = (was.at(), now.at());
        let f = move |q: P2| turned(q - was_at, P2(0.0, 0.0), spin) + at;
        let moved = a.moved(&f, now.z() - was.z());
        let fits = off.iter().all(|&(k, p)| {
            let q = moved.place(k);
            q.at().dist(p.at()) <= 0.01 && (q.z() - p.z()).abs() <= 0.01 && angle_gap(p.angle(), q.angle()) <= 1e-6
        });
        return fits.then_some(moved);
    }
    // One item of a linear array or a matrix, moved and not turned: the spacing from the first.
    let [(i, now)] = off else { return None };
    if !matches!(a.kind, Kind::Linear | Kind::Matrix) || angle_gap(now.angle(), a.turn) > 1e-6 {
        return None;
    }
    let count = a.count.max(1);
    let (col, row) = (i % count, i / count);
    let mut b = a.clone();
    let spaces = |n: usize| a.fit.spaces(n, false);
    let (at, z) = (now.at(), now.z());
    match (col, row) {
        (0, 0) => {
            // The first moved: the last stays, the spacing between them.
            let last = a.place(a.count - 1);
            let last2 = a.place((a.rows - 1) * count);
            b.at = at;
            b.rise = z;
            let k = spaces(a.count) / (a.count - 1) as f64;
            b.to = (last.at() - at) * k;
            b.up = (last.z() - z) * k;
            if a.rows > 1 {
                let k2 = spaces(a.rows) / (a.rows - 1) as f64;
                b.to2 = (last2.at() - at) * k2;
                b.up2 = (last2.z() - z) * k2;
            }
        }
        (c, 0) => {
            let k = spaces(a.count) / c as f64;
            b.to = (at - a.at) * k;
            b.up = (z - a.rise) * k;
        }
        (0, r) => {
            let k = spaces(a.rows) / r as f64;
            b.to2 = (at - a.at) * k;
            b.up2 = (z - a.rise) * k;
        }
        _ => return None,
    }
    b.to = commands::micron(b.to);
    b.to2 = commands::micron(b.to2);
    (b.up, b.up2) = (round_z(b.up), round_z(b.up2));
    b.places = b.laid_out();
    layout(&b).ok().map(|()| b)
}

/// Where place `p` of array `a` is in plan: a group's origin, or a door's or a window's point on its wall.
pub fn plan_point(m: &Model, a: &Array, p: Place) -> P2 {
    match a.host.and_then(|h| m.wall(h)) {
        Some(w) => Axis::of(w).at(p.at().0, 0.0),
        None => p.at(),
    }
}

/// Where place `p` of array `a` is in space: in plan, and its height over the project's zero (a group's level and offset,
/// an opening's wall base and sill).
pub fn point3(m: &Model, a: &Array, p: Place) -> [f64; 3] {
    let at = plan_point(m, a, p);
    let base = match a.host.and_then(|h| m.wall(h)) {
        Some(w) => m.base_z(w),
        None => a
            .members
            .iter()
            .find_map(|g| m.elements.get(*g))
            .and_then(|e| match e {
                Element::ModelGroup(g) => Some(m.elevation(g.level)),
                _ => None,
            })
            .unwrap_or(0.0),
    };
    [at.0, at.1, base + p.z()]
}

/// What a front end shows of an array whose item is selected: each item's origin, the line or arc through them, the
/// place its count is shown and the grip that drags its spacing (the second item's, or the last's, as its fit says).
#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    pub id: Id,
    pub kind: Kind,
    pub count: usize,
    pub rows: usize,
    /// Each item's origin in plan, a matrix's row after row, whether its item is there or not.
    pub origins: Vec<P2>,
    /// Each item's origin in space, as `origins`.
    pub points: Vec<[f64; 3]>,
    /// The line through the first row's items (an arc's, a path's, as drawn).
    pub line: Vec<P2>,
    /// Where its count is written: past its last item, along its line.
    pub count_at: P2,
    /// A matrix's: where its rows' count is written.
    pub rows_at: Option<P2>,
    /// The grip that drags its spacing, at the item its fit measures to.
    pub grip: P2,
    /// Which item that is.
    pub grip_item: usize,
    /// A radial array's centre.
    pub centre: Option<P2>,
}

/// The controls of array `id`, as [`Controls`] says.
pub fn controls(m: &Model, id: Id) -> Option<Controls> {
    let a = get(m, id)?;
    let places: Vec<Place> = (0..a.items()).map(|i| a.place(i)).collect();
    let origins: Vec<P2> = places.iter().map(|p| plan_point(m, a, *p)).collect();
    let points: Vec<[f64; 3]> = places.iter().map(|p| point3(m, a, *p)).collect();
    let row: Vec<P2> = origins.iter().take(a.count).copied().collect();
    let line = match a.kind {
        Kind::Radial if !a.tilted() => {
            let (r, from) = (a.at.dist(a.centre), heading(a.at - a.centre));
            let down = a.axis.is_some_and(|k| k[2] < 0.0);
            let sweep = a.angle_step() * (a.count - 1) as f64 * if down { -1.0 } else { 1.0 };
            let n = ((sweep.abs() / 5.0).ceil() as usize).clamp(2, 180);
            (0..=n).map(|k| a.centre + polar(r, from + sweep * k as f64 / n as f64)).collect()
        }
        Kind::Path => {
            let c = a.curve()?;
            let w = Walk::of(&c);
            let reach = a.path_step() * (a.count - 1) as f64;
            let mut pts: Vec<P2> = w.points.iter().filter(|(d, _, _)| *d <= reach).map(|(_, _, p)| *p).collect();
            pts.push(w.at(reach).0);
            pts.into_iter().map(|p| p + (a.at - w.at(0.0).0)).collect()
        }
        _ => row.clone(),
    };
    let last = *row.last()?;
    let before = row.get(row.len().saturating_sub(2)).copied().unwrap_or(a.at);
    let along = if last.dist(before) > TOL { (last - before).unit() } else { P2(1.0, 0.0) };
    let grip_item = if a.fit == Fit::Second { 1 } else { a.count - 1 };
    let rows_at = (a.kind == Kind::Matrix && a.rows > 1).then(|| {
        let end = origins[(a.rows - 1) * a.count];
        let first = origins[0];
        let d = if end.dist(first) > TOL { (end - first).unit() } else { P2(0.0, 1.0) };
        end + d * 600.0
    });
    Some(Controls {
        id,
        kind: a.kind,
        count: a.count,
        rows: a.rows,
        origins: origins.clone(),
        points,
        line,
        count_at: last + along * 600.0,
        rows_at,
        grip: origins.get(grip_item).copied().unwrap_or(last),
        grip_item,
        centre: (a.kind == Kind::Radial && !a.tilted()).then_some(a.centre),
    })
}

fn polar(r: f64, deg: f64) -> P2 {
    P2(r * deg.to_radians().cos(), r * deg.to_radians().sin())
}

/// Array `id` with its grip item dragged to `to` (in plan), and what `edit_array` takes to make it so: its `to` (linear,
/// matrix), `angle` (radial) or `spacing` (along a path, with fit second). None when the drag gives no layout. A door's or
/// a window's array is dragged along its wall.
pub fn dragged(m: &Model, id: Id, to: P2) -> Option<(Array, Value)> {
    let a = get(m, id)?;
    let i = if a.fit == Fit::Second { 1 } else { a.count - 1 };
    let spaces = a.fit.spaces(a.count, false);
    let along_by = i as f64;
    let mut b = a.clone();
    let p = match a.kind {
        Kind::Linear | Kind::Matrix => {
            let start = plan_point(m, a, a.place(0));
            let v = commands::micron((to - start) * (spaces / along_by));
            if v.length() <= TOL && a.up == 0.0 {
                return None;
            }
            b.to = match a.host.and_then(|h| m.wall(h)) {
                Some(w) => P2(round_z(along(&Axis::of(w), a.at.0, v)), 0.0),
                None => v,
            };
            if a.up != 0.0 { json!({"id": id, "to": [v.0, v.1, a.up]}) } else { json!({"id": id, "to": [v.0, v.1]}) }
        }
        Kind::Radial => {
            if (a.angle.abs() - 360.0).abs() < 1e-6 && a.fit == Fit::Last || a.tilted() {
                return None;
            }
            // The turn from the first to the drag, the whole turns nearest the one it had.
            let down = if a.axis.is_some_and(|k| k[2] < 0.0) { -1.0 } else { 1.0 };
            let had = a.angle_step() * along_by;
            let raw = (heading(to - a.centre) - heading(a.at - a.centre)) * down;
            let turn = raw + 360.0 * ((had - raw) / 360.0).round();
            let total = commands::degrees(turn / along_by * spaces);
            if !(total.abs() > 1e-3 && total.abs() <= 360.0) {
                return None;
            }
            b.angle = total;
            json!({"id": id, "angle": total})
        }
        Kind::Path => {
            if a.fit != Fit::Second {
                return None;
            }
            let w = Walk::of(&a.curve()?);
            // How far along the path the point nearest the drag is.
            let q = to - (a.at - w.at(0.0).0);
            let s = w
                .points
                .windows(2)
                .filter_map(|pair| {
                    let (&(s0, _, p0), &(s1, _, p1)) = (pair.first()?, pair.get(1)?);
                    let t = crate::geom::param_on_segment(q, p0, p1).clamp(0.0, 1.0);
                    let at = p0 + (p1 - p0) * t;
                    Some((at.dist(q), s0 + (s1 - s0) * t))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map(|(_, s)| (s / along_by * 1e3).round() / 1e3)?;
            if s <= TOL {
                return None;
            }
            b.spacing = s;
            json!({"id": id, "spacing": s})
        }
    };
    if layout(&b).is_err() {
        return None;
    }
    if b.host.is_some() {
        let first = b.members.iter().find_map(|g| m.elements.get(*g));
        let width = first.and_then(|e| m.opening_dims(e).ok()).map_or(0.0, |t| t.width);
        in_wall(m, &b, width).ok()?;
    }
    b.places = b.laid_out();
    Some((b, p))
}
