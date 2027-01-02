//! Steel connections: the plates, angles and bolts that join a beam's end to a girder or a column, and a column to what it stands
//! on or carries. An element of its own, which holds what it joins and how ([`Connection`]) and never its shape: [`shape`] works
//! that out from the members as they are, so a connection follows a member moved, raised or given another section.
//!
//! Five kinds ([`ConnectionKind`]): a shear tab, a pair of clip angles and a seat at a beam's end; a cap plate and a base plate at a
//! column's. A beam ends at a girder's flange by itself, but runs on into a column, so a connection to a column holds the beam's
//! end clear of it by its `gap` ([`keep`]). The sizes a project's first types have are practice, from the structural code's
//! `steel_connections` ([`SteelConnections`]); after that they are the types'.
//!
//! Not worked out: strength, welds, holes in the members and copes. A connection is as its type says, whatever it carries.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::ids::{Changed, Guid, Id};
use crate::model::{Element, Model, RunType, TOL, heading};
use crate::profiles::{SIDES, Shape as Section};
use crate::runs::Geom;
use crate::view3d::{P3, add, mul};

#[path = "connection/command.rs"]
pub(crate) mod command;

/// Its category.
pub const CATEGORY: &str = "connection";
/// How far short of a support's face a beam's line may end and still meet it, mm.
const NEAR: f64 = 100.0;
/// How wide a hexagon bolt's head is across its corners, for one 1 mm across.
const ACROSS: f64 = 1.7;
/// The most `gap` holds a beam's end off its support, mm.
pub const MAX_GAP: f64 = 500.0;
/// The most any size of a type may be, mm.
pub const MAX_SIZE: f64 = 5000.0;
/// The most rows or columns of bolts.
pub const MAX_BOLTS: u32 = 50;

/// What a connection is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    /// A plate on the support's face, bolted to one side of the beam's web.
    ShearTab,
    /// An angle on each side of the beam's web, bolted to it and to the support.
    ClipAngles,
    /// An angle on the support's face the beam's bottom flange sits on.
    Seat,
    /// A plate on a column's top, under the beam it carries, if any.
    CapPlate,
    /// A plate at a column's foot, with its anchor bolts.
    BasePlate,
}

impl ConnectionKind {
    pub const ALL: [ConnectionKind; 5] =
        [ConnectionKind::ShearTab, ConnectionKind::ClipAngles, ConnectionKind::Seat, ConnectionKind::CapPlate, ConnectionKind::BasePlate];
    /// Its word in a file and a command.
    pub fn word(self) -> &'static str {
        match self {
            ConnectionKind::ShearTab => "shear_tab",
            ConnectionKind::ClipAngles => "clip_angles",
            ConnectionKind::Seat => "seat",
            ConnectionKind::CapPlate => "cap_plate",
            ConnectionKind::BasePlate => "base_plate",
        }
    }
    pub fn parse(s: &str) -> Option<ConnectionKind> {
        Self::ALL.into_iter().find(|k| k.word() == s)
    }
    /// The name of the type a project's first of it brings.
    pub fn starter(self) -> &'static str {
        match self {
            ConnectionKind::ShearTab => "Shear Tab",
            ConnectionKind::ClipAngles => "Double-Angle Clip",
            ConnectionKind::Seat => "Seat Angle",
            ConnectionKind::CapPlate => "Cap Plate",
            ConnectionKind::BasePlate => "Base Plate",
        }
    }
    /// Whether it is at a column's end, not a beam's.
    pub fn on_column(self) -> bool {
        matches!(self, ConnectionKind::CapPlate | ConnectionKind::BasePlate)
    }
}

/// Which end of its member a connection is at: a beam's start or end, a column's base or top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Start,
    End,
    Base,
    Top,
}

/// Which side of the beam's web a shear tab is on, looking along the beam from its start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Left,
    Right,
}

impl Side {
    pub fn flipped(self) -> Side {
        if self == Side::Left { Side::Right } else { Side::Left }
    }
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}
fn none(n: &u32) -> bool {
    *n == 0
}

/// A connection type, mm. `rows`, `columns`, `width` and `depth` at 0 are worked out from the members.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionType {
    pub kind: ConnectionKind,
    /// How thick its plate is, or its angles' legs.
    pub thickness: f64,
    /// An angle's leg.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub leg: f64,
    /// A cap or base plate's size along the column's width and its depth; a seat's `width` across the beam.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth: f64,
    /// How far a cap or base plate goes past its column where its size is worked out.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub overhang: f64,
    /// Its bolts' diameter, spacing and distance from an edge.
    pub bolt: f64,
    pub pitch: f64,
    pub edge: f64,
    /// Bolts one over another, and side by side along the beam; along a base plate's depth and width.
    #[serde(default, skip_serializing_if = "none")]
    pub rows: u32,
    #[serde(default, skip_serializing_if = "none")]
    pub columns: u32,
    /// How deep a bolt goes into what is solid (a footing, a concrete column).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub embed: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl ConnectionType {
    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let ConnectionType {
            kind: _,
            thickness: _,
            leg: _,
            width: _,
            depth: _,
            overhang: _,
            bolt: _,
            pitch: _,
            edge: _,
            rows: _,
            columns: _,
            embed: _,
            material,
        } = self;
        crate::names::material(material, crate::names::Slot::MATERIAL, f);
    }
}

/// The sizes a project's first connection types have: the structural code's `steel_connections`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteelConnections {
    pub bolt_diameter: f64,
    pub bolt_pitch: f64,
    pub bolt_edge: f64,
    pub tab_thickness: f64,
    pub angle_leg: f64,
    pub angle_thickness: f64,
    pub plate_thickness: f64,
    pub plate_overhang: f64,
    pub anchor_diameter: f64,
    pub anchor_embedment: f64,
    /// How far a beam's end is held off a column.
    pub beam_gap: f64,
}

impl crate::codes::Section for SteelConnections {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Structural;
    const KEY: &'static str = "steel_connections";
    fn check(&self) -> Result<(), String> {
        for (k, v) in [
            ("bolt_diameter", self.bolt_diameter),
            ("bolt_pitch", self.bolt_pitch),
            ("bolt_edge", self.bolt_edge),
            ("tab_thickness", self.tab_thickness),
            ("angle_leg", self.angle_leg),
            ("angle_thickness", self.angle_thickness),
            ("plate_thickness", self.plate_thickness),
            ("plate_overhang", self.plate_overhang),
            ("anchor_diameter", self.anchor_diameter),
            ("anchor_embedment", self.anchor_embedment),
        ] {
            if !(v.is_finite() && v > 0.0 && v <= MAX_SIZE) {
                return Err(format!("steel connections: `{k}` is over 0 and up to {MAX_SIZE} mm, not {v}"));
            }
        }
        if !(0.0..=MAX_GAP).contains(&self.beam_gap) {
            return Err(format!("steel connections: `beam_gap` is 0 to {MAX_GAP} mm, not {}", self.beam_gap));
        }
        for kind in ConnectionKind::ALL {
            check_type(&format!("steel connections: a {}", kind.word()), &self.starter(kind))?;
        }
        Ok(())
    }
}

impl SteelConnections {
    /// The type of `kind` these sizes make.
    pub fn starter(&self, kind: ConnectionKind) -> ConnectionType {
        let plate = kind.on_column();
        let angle = matches!(kind, ConnectionKind::ClipAngles | ConnectionKind::Seat);
        ConnectionType {
            kind,
            thickness: match kind {
                ConnectionKind::ShearTab => self.tab_thickness,
                _ if angle => self.angle_thickness,
                _ => self.plate_thickness,
            },
            leg: if angle { self.angle_leg } else { 0.0 },
            width: 0.0,
            depth: 0.0,
            overhang: if plate { self.plate_overhang } else { 0.0 },
            bolt: if kind == ConnectionKind::BasePlate { self.anchor_diameter } else { self.bolt_diameter },
            pitch: self.bolt_pitch,
            edge: self.bolt_edge,
            rows: 0,
            columns: 0,
            embed: self.anchor_embedment,
            material: String::new(),
        }
    }
}

/// A connection of type `type_name` at `end` of `member`, to `support`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    #[serde(rename = "type")]
    pub type_name: String,
    /// The beam or structural column it is at the end of.
    pub member: Guid,
    pub end: End,
    /// The girder or structural column a beam's is on; the beam a cap plate carries, if any. A base plate has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support: Option<Guid>,
    #[serde(default, skip_serializing_if = "is_left")]
    pub side: Side,
    /// How far it holds the beam's end off the support, mm: it sets the beam's extension there. None, the beam ends as it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f64>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

fn is_left(s: &Side) -> bool {
    *s == Side::Left
}

impl Connection {
    /// Whether it goes with what is `gone`: either of what it joins.
    pub(crate) fn goes_with(&self, gone: &std::collections::BTreeSet<Guid>) -> bool {
        gone.contains(&self.member) || self.support.is_some_and(|s| gone.contains(&s))
    }
    /// What it joins, by `to`.
    /// The same on its beam run the other way.
    pub(crate) fn turned(&self) -> Connection {
        let end = match self.end {
            End::Start => End::End,
            End::End => End::Start,
            of_column => of_column,
        };
        Connection { end, side: self.side.flipped(), ..self.clone() }
    }
    pub(crate) fn point_at(&mut self, to: impl Fn(Guid) -> Guid) {
        self.member = to(self.member);
        self.support = self.support.map(to);
    }
}

/// What a part of a connection is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Plate,
    Angle,
    Bolt,
    /// A bolt into what is solid.
    Anchor,
}

/// One plate, angle or bolt, worked out.
#[derive(Clone, Debug)]
pub struct Part {
    /// Its lasting key in the connection: `plate`, `angle/0`, `bolt/3`.
    pub key: String,
    pub kind: PartKind,
    /// Its closed solids, facing out.
    pub solids: Vec<Vec<[P3; 3]>>,
    /// A bolt's diameter, and its length under the head; an angle's length.
    pub diameter: f64,
    pub length: f64,
}

impl Part {
    /// Its volume, mm³.
    pub fn volume(&self) -> f64 {
        self.solids.iter().map(|s| crate::downspout::volume(s)).sum()
    }
    /// Whether it is a bolt.
    pub fn bolt(&self) -> bool {
        matches!(self.kind, PartKind::Bolt | PartKind::Anchor)
    }
}

/// A connection worked out.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub parts: Vec<Part>,
}

impl Shape {
    pub fn tris(&self) -> Vec<[P3; 3]> {
        self.parts.iter().flat_map(|p| p.solids.iter().flatten().copied()).collect()
    }
    /// How low and how high it reaches, mm.
    pub fn span(&self) -> (f64, f64) {
        let heights = self.parts.iter().flat_map(|p| p.solids.iter().flatten().flatten()).map(|p| p[2]);
        heights.fold((f64::MAX, f64::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)))
    }
    pub fn bolts(&self) -> usize {
        self.parts.iter().filter(|p| p.bolt()).count()
    }
    /// Its weight in steel, kg.
    pub fn weight(&self) -> f64 {
        self.parts.iter().map(Part::volume).sum::<f64>() * 1e-9 * crate::profiles::STEEL_DENSITY
    }
    fn plate(&mut self, key: &str, solid: Vec<[P3; 3]>) {
        self.parts.push(Part { key: key.into(), kind: PartKind::Plate, solids: vec![solid], diameter: 0.0, length: 0.0 });
    }
    fn angle(&mut self, solid: Vec<[P3; 3]>, length: f64) {
        let n = self.parts.iter().filter(|p| p.kind == PartKind::Angle).count();
        self.parts.push(Part { key: format!("angle/{n}"), kind: PartKind::Angle, solids: vec![solid], diameter: 0.0, length });
    }
    /// A bolt `d` across whose head sits at `at`, through `grip` mm the way of unit vector `way`; an anchor has a nut for its head.
    fn bolt(&mut self, at: P3, way: P3, grip: f64, d: f64, kind: PartKind) {
        // Drawn in the proportions a hexagon bolt has: across its corners, its head's and its nut's height.
        let (across, head, nut) = (ACROSS * d, 0.65 * d, 0.8 * d);
        let from = |s: f64| add(at, mul(way, s));
        let disc = |c: P3, r: f64, sides: usize| ring_round(c, way, r, sides);
        let mut solids = vec![prism(&disc(from(-head), across / 2.0, 6), mul(way, head))];
        let length = if kind == PartKind::Bolt { grip + nut + 0.3 * d } else { grip };
        solids.push(prism(&disc(at, d / 2.0, SIDES / 2), mul(way, length)));
        if kind == PartKind::Bolt {
            solids.push(prism(&disc(from(grip), across / 2.0, 6), mul(way, nut)));
        }
        let n = self.bolts();
        self.parts.push(Part { key: format!("bolt/{n}"), kind, solids, diameter: d, length });
    }
    /// A bolt through a plate `t` thick into something `behind` thick: through it, or, solid, `embed` into it.
    fn bolt_into(&mut self, at: P3, way: P3, t: &ConnectionType, behind: f64) {
        if behind > 5.0 * t.bolt {
            self.bolt(at, way, t.thickness + t.embed.min(behind * 0.8), t.bolt, PartKind::Anchor);
        } else {
            self.bolt(at, way, t.thickness + behind, t.bolt, PartKind::Bolt);
        }
    }
}

/// A circle of `sides` corners round `c`, square to unit vector `way`.
fn ring_round(c: P3, way: P3, r: f64, sides: usize) -> Vec<P3> {
    let off = if way[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let u = crate::view3d::unit(crate::view3d::cross(way, off));
    let v = crate::view3d::cross(way, u);
    let step = std::f64::consts::TAU / sides as f64;
    (0..sides).map(|k| (step * k as f64).sin_cos()).map(|(s, k)| add(c, add(mul(u, r * k), mul(v, r * s)))).collect()
}

/// The closed solid of flat `ring` carried `by`: its corners all seen from its first, as a convex ring's are from any, and an
/// angle's from its inner one.
fn prism(ring: &[P3], by: P3) -> Vec<[P3; 3]> {
    let mut out = Vec::with_capacity(4 * ring.len());
    let Some((first, rest)) = ring.split_first() else { return out };
    for w in rest.windows(2) {
        if let [a, b] = w {
            out.push([*first, *b, *a]);
            out.push([add(*first, by), add(*a, by), add(*b, by)]);
        }
    }
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        out.push([*a, *b, add(*b, by)]);
        out.push([*a, add(*b, by), add(*a, by)]);
    }
    if crate::downspout::volume(&out) < 0.0 {
        out.iter_mut().for_each(|t| t.swap(1, 2));
    }
    out
}

/// Axes at a beam's end: `s` out along the beam toward its support from the end of its line, `x` to the left of the way it runs,
/// `y` up from its middle.
struct Axes {
    o: P3,
    u: P2,
    n: P2,
}

impl Axes {
    fn at(&self, s: f64, x: f64, y: f64) -> P3 {
        let p = P2(self.o[0], self.o[1]) + self.u * s + self.n * x;
        [p.0, p.1, self.o[2] + y]
    }
    fn plan(&self, p: P2) -> P2 {
        let d = p - P2(self.o[0], self.o[1]);
        P2(d.dot(self.u), d.dot(self.n))
    }
    fn u3(&self) -> P3 {
        [self.u.0, self.u.1, 0.0]
    }
    fn n3(&self) -> P3 {
        [self.n.0, self.n.1, 0.0]
    }
    /// The box between two corners, each (s, x, y).
    fn slab(&self, [s0, x0, y0]: P3, [s1, x1, y1]: P3) -> Vec<[P3; 3]> {
        prism(&[self.at(s0, x0, y0), self.at(s1, x0, y0), self.at(s1, x1, y0), self.at(s0, x1, y0)], [0.0, 0.0, y1 - y0])
    }
}

/// Where the line at height `y` crosses a section: the solid stretches of it, from left to right, those that touch made one.
fn crossings(t: &RunType, y: f64) -> Vec<(f64, f64)> {
    let Some(p) = &t.profile else {
        return if y.abs() < t.depth / 2.0 && !t.round { vec![(-t.width / 2.0, t.width / 2.0)] } else { Vec::new() };
    };
    let mut spans: Vec<(f64, f64)> = p.pieces(t.width, t.depth).iter().filter_map(|piece| across(&piece.ring(), y)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match out.last_mut() {
            Some(last) if a <= last.1 + TOL => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Where convex `ring` lies on the line at height `y`.
fn across(ring: &[P2], y: f64) -> Option<(f64, f64)> {
    let hits = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .filter(|(a, b)| (a.1 > y) != (b.1 > y))
        .map(|(a, b)| a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1));
    let (lo, hi) = hits.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    (hi - lo > 1e-9).then_some((lo, hi))
}

/// From and to, mm.
type Range = (f64, f64);

/// What a beam's end is on, as it stands in the beam's axes.
enum Support {
    /// A girder square to the beam: its section, where its middle is along `s` and up `y`, which way its section's x goes along `s`,
    /// and where it starts and ends along `x`.
    Girder { t: Box<RunType>, s: f64, y: f64, sign: f64, x: (f64, f64) },
    /// A column: its outline in the beam's axes, its foot and top, and its wall where it is hollow.
    Column { ring: Vec<P2>, y: (f64, f64), wall: Option<f64> },
}

impl Support {
    /// Its face toward the beam at `x` and `y`, and how thick it is behind it.
    fn face(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        match self {
            Support::Girder { t, s, y: mid, sign, x: ends } => {
                if !(ends.0 - TOL..=ends.1 + TOL).contains(&x) {
                    return None;
                }
                let spans = crossings(t, y - mid);
                let first = if *sign > 0.0 { spans.first() } else { spans.last() }?;
                let near = if *sign > 0.0 { first.0 } else { -first.1 };
                Some((s + near, first.1 - first.0))
            }
            Support::Column { ring, y: ends, wall } => {
                if !(ends.0 - TOL..=ends.1 + TOL).contains(&y) {
                    return None;
                }
                let mut hits = ray(ring, x);
                hits.sort_by(f64::total_cmp);
                let (near, far) = (*hits.first()?, *hits.get(1)?);
                Some((near, wall.unwrap_or(far - near).min(far - near)))
            }
        }
    }
    /// Its far side from the beam, along `s`.
    fn far(&self) -> f64 {
        match self {
            Support::Girder { t, s, .. } => s + t.width / 2.0,
            Support::Column { ring, .. } => ring.iter().map(|p| p.0).fold(f64::MIN, f64::max),
        }
    }
    /// How far along `s` a beam `w` wide between heights `lo` and `hi` can go before it runs into it.
    fn stop(&self, w: f64, lo: f64, hi: f64) -> Option<f64> {
        let half = w / 2.0;
        let stop = match self {
            Support::Girder { t, s, y, sign, .. } => {
                let rings: Vec<Vec<P2>> = match &t.profile {
                    Some(p) => p.pieces(t.width, t.depth).iter().map(|p| p.ring()).collect(),
                    None => vec![vec![P2(-t.width / 2.0, -t.depth / 2.0), P2(t.width / 2.0, t.depth / 2.0)]],
                };
                let near = rings.iter().filter_map(|r| {
                    let (a, b) = r.iter().fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.1), b.max(q.1)));
                    (y + a < hi - TOL && y + b > lo + TOL).then(|| r.iter().map(|q| q.0 * sign).fold(f64::MAX, f64::min))
                });
                s + near.fold(f64::MAX, f64::min)
            }
            Support::Column { ring, .. } => {
                let inside = ring.iter().filter(|p| p.1.abs() < half).map(|p| p.0);
                inside.chain(ray(ring, half)).chain(ray(ring, -half)).fold(f64::MAX, f64::min)
            }
        };
        (stop.abs() < 1e9).then_some(stop)
    }
    /// Whether its face is one plane at `s` over `xs` by `ys`: at its corners, its edges' middles and its own.
    fn flat(&self, s: f64, (x0, x1): (f64, f64), (y0, y1): (f64, f64)) -> bool {
        // A hair inside, where a plate as wide as the face ends.
        let e = 0.01;
        let mid = |a: f64, b: f64| [a + e, (a + b) / 2.0, b - e];
        mid(x0, x1).into_iter().all(|x| mid(y0, y1).into_iter().all(|y| self.face(x, y).is_some_and(|(f, _)| (f - s).abs() <= TOL)))
    }
}

/// Where the line at `x` crosses `ring`, along `s`.
fn ray(ring: &[P2], x: f64) -> Vec<f64> {
    // Off a corner by nothing that shows, so a line along an edge crosses it once.
    let x = x + 1e-7;
    let sides = ring.iter().zip(ring.iter().cycle().skip(1));
    sides.filter(|(a, b)| (a.1 > x) != (b.1 > x)).map(|(a, b)| a.0 + (b.0 - a.0) * (x - a.1) / (b.1 - a.1)).collect()
}

/// A beam's end at its support, worked out.
struct Joint<'a> {
    axes: Axes,
    beam: Id,
    t: &'a RunType,
    support: Support,
    /// How far the beam's body reaches along `s`, and how much of that is its own extension.
    reach: f64,
    /// Whether that end is cut at an angle to another beam's there.
    mitred: bool,
    extension: f64,
    /// How long the beam is, or its segment there.
    length: f64,
}

fn element(m: &Model, g: Guid) -> Option<(Id, &Element)> {
    let id = m.elements.id(g)?;
    Some((id, m.elements.get(id)?))
}

/// The part of member `e` with one section nearest a joint, by `far`: itself, or a segment of a stacked one. A member that isn't
/// a plain prism of a section is refused.
fn part<'a>(m: &Model, id: Id, e: &'a Element, far: impl Fn(&Element) -> f64) -> Result<Cow<'a, Element>, String> {
    let name = if matches!(e, Element::Beam(_)) { "beam" } else { "structural column" };
    if m.is_member_family(e) {
        return Err(format!("{name} {id} is of a custom family; only one with a section takes a connection yet"));
    }
    if m.is_shaped(e) {
        return Err(format!("{name} {id} leans, curves or has an end cut its own way; only a plain one takes a connection yet"));
    }
    let parts = m.member_parts(e).into_iter();
    parts.min_by(|a, b| far(a).total_cmp(&far(b))).ok_or_else(|| format!("{name} {id} has no length"))
}

/// How far beam `e`'s line is from `p` in plan.
fn aside(e: &Element, p: P2) -> f64 {
    e.run().map_or(f64::MAX, |r| crate::geom::dist_to_segment(p, r.start, r.end))
}

/// How far structural column `e` is over or under height `z`.
fn over(m: &Model, e: &Element, z: f64) -> f64 {
    let (foot, top) = m.column_span(e);
    (foot - z).max(z - top).max(0.0)
}

/// Member `of` was split into `parts`, its first still `of`: what was connected to it is connected to the part it is at.
pub(crate) fn split(m: &mut Model, of: Guid, parts: &[Id]) {
    let parts: Vec<Guid> = parts.iter().map(|id| m.guid(*id)).collect();
    let Some(&last) = parts.last() else { return };
    for id in m.rare(CATEGORY) {
        let Some(Element::Connection(c)) = m.elements.get(id) else { continue };
        let mut to = c.clone();
        if c.member == of && matches!(c.end, End::End | End::Top) {
            to.member = last;
        }
        if c.support == Some(of) {
            let on = |g: &Guid| shape(m, &Connection { support: Some(*g), ..to.clone() }).is_ok();
            to.support = parts.iter().copied().find(on).or(c.support);
        }
        if to != *c {
            m.elements.insert(id, Element::Connection(to));
        }
    }
}

fn joint<'a>(m: &'a Model, c: &Connection) -> Result<Joint<'a>, String> {
    let Some((beam, e @ Element::Beam(r))) = element(m, c.member) else { return Err("its member isn't a beam".into()) };
    let node = if c.end == End::Start { r.start } else { r.end };
    let e = part(m, beam, e, |p| aside(p, node))?;
    let (Some(g), Some(t)) = (m.run_geom(&e), m.run_type(&e)) else { return Err(format!("beam {beam} has no type")) };
    if !crate::runs::joinable(&g) {
        return Err(format!("beam {beam} slopes; only a level beam takes a connection yet"));
    }
    let way = (P2(g.b[0], g.b[1]) - P2(g.a[0], g.a[1])).unit();
    let (o, u, extension) = match c.end {
        End::Start => (g.a, way * -1.0, r.start_extension),
        End::End => (g.b, way, r.end_extension),
        End::Base | End::Top => return Err("a beam's `end` is start or end".into()),
    };
    let axes = Axes { o, u, n: way.perp() };
    let (id, on) =
        c.support.and_then(|s| element(m, s)).ok_or("it needs a `support`: the girder or the structural column the beam is on")?;
    let support = support(m, &axes, id, on, beam)?;
    // Held, it stands square where its extension puts it (`runs::cap_with_ext`); else as it is trimmed to what it joins.
    let cap = if c.gap.is_some() { None } else { crate::runs::joined_cap(m, beam, c.end == End::End, &g, None) };
    let (near, reach) = cap.map_or((extension, extension), |cap| {
        cap.into_iter().map(|p| axes.plan(p).0).fold((f64::MAX, f64::MIN), |(lo, hi), s| (lo.min(s), hi.max(s)))
    });
    let (lo, hi) = (-t.depth / 2.0, t.depth / 2.0);
    let stop = support.stop(t.width, lo, hi).filter(|stop| *stop <= NEAR && support.far() >= -NEAR);
    // Heights that miss, or a side that does.
    let meets = match &support {
        Support::Girder { t, y, x, .. } => y + t.depth / 2.0 > lo + TOL && y - t.depth / 2.0 < hi - TOL && x.0 <= TOL && x.1 >= -TOL,
        Support::Column { y, .. } => y.1 > lo + TOL && y.0 < hi - TOL,
    };
    if stop.is_none() || !meets {
        return Err(format!(
            "beam {beam} doesn't meet {} {id} at its {}: bring that end of its line onto it",
            on.category(),
            if c.end == End::Start { "start" } else { "end" }
        ));
    }
    Ok(Joint { axes, beam, t, support, reach, mitred: reach - near > 1.0, extension, length: g.plan_length() })
}

/// Element `on` as a support in the axes of beam `beam`'s end.
fn support(m: &Model, axes: &Axes, id: Id, on: &Element, beam: Id) -> Result<Support, String> {
    match on {
        Element::Beam(_) => {
            let on = part(m, id, on, |p| aside(p, P2(axes.o[0], axes.o[1])))?;
            let (Some(g), Some(t)) = (m.run_geom(&on), m.run_type(&on)) else { return Err(format!("beam {id} has no type")) };
            if !crate::runs::joinable(&g) {
                return Err(format!("beam {id} slopes; only a level one takes a connection yet"));
            }
            let (a, b) = (axes.plan(P2(g.a[0], g.a[1])), axes.plan(P2(g.b[0], g.b[1])));
            // Square to the beam, by its length: no more out of square than shows.
            if (b.0 - a.0).abs() > g.plan_length() * 1e-3 {
                return Err(format!("beam {beam} isn't square to beam {id}; only a square joint takes a connection yet"));
            }
            // A section's x is to the left of its run, in the model: these axes are turned over at a beam's start.
            let left = (P2(g.b[0], g.b[1]) - P2(g.a[0], g.a[1])).unit().perp();
            let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
            Ok(Support::Girder {
                t: Box::new(t.clone()),
                s: a.0 - a.1 * (b.0 - a.0) / (b.1 - a.1),
                y: g.a[2] - axes.o[2],
                sign: left.dot(axes.u).signum(),
                x: (lo, hi),
            })
        }
        Element::StructuralColumn(_) => {
            let on = part(m, id, on, |p| over(m, p, axes.o[2]))?;
            let t = m.column_type(&on).ok_or_else(|| format!("structural column {id} has no type"))?;
            let (foot, top) = m.column_span(&on);
            Ok(Support::Column {
                ring: m.column_outline(&on).into_iter().map(|p| axes.plan(p)).collect(),
                y: (foot - axes.o[2], top - axes.o[2]),
                wall: t.profile.as_ref().filter(|p| p.hollow()).map(|p| p.thickness),
            })
        }
        other => Err(format!("a beam is connected to a beam or a structural column, not {} {id}", other.category())),
    }
}

impl Joint<'_> {
    /// The beam's web: its faces across, and how low and high it runs clear of the flanges and their fillets.
    fn web(&self) -> Result<(Range, Range), String> {
        let none = || format!("beam {} has no web to bolt to; its type needs an I, U or T section, or use a seat", self.beam);
        let p = self.t.profile.as_ref().ok_or_else(none)?;
        let (half, off) = (self.t.depth / 2.0, p.taper(self.t.width).1 + p.radius);
        let (lo, hi) = match p.shape {
            Section::I | Section::U => (-half + off, half - off),
            Section::T if p.turned => (-half + off, half),
            Section::T => (-half, half - off),
            _ => return Err(none()),
        };
        let spans = crossings(self.t, (lo + hi) / 2.0);
        Ok((*spans.first().ok_or_else(none)?, (lo, hi)))
    }

    /// The support's face, the rows of bolts and their heights, and the plate's or the angles' height, for one that is over `xs`
    /// across: as many rows as its web and the support's face take, unless the type says.
    fn rows(&self, t: &ConnectionType, xs: &[Range]) -> Result<(f64, f64, Vec<f64>, Range), String> {
        let (_, (lo, hi)) = self.web()?;
        let mid = (lo + hi) / 2.0;
        let height = |n: u32| f64::from(n.saturating_sub(1)) * t.pitch + 2.0 * t.edge;
        let fit = ((hi - lo - 2.0 * t.edge) / t.pitch + 1e-9).floor() + 1.0;
        if hi - lo + TOL < height(t.rows.max(1)) {
            return Err(format!(
                "{} row(s) of bolts need {:.0} mm of web and beam {} has {:.0} clear of its flanges; give the type fewer `rows`, or a smaller `pitch` or `edge`",
                t.rows.max(1),
                height(t.rows.max(1)),
                self.beam,
                hi - lo
            ));
        }
        let most = (fit.clamp(1.0, f64::from(MAX_BOLTS))) as u32;
        let tries: Vec<u32> = if t.rows > 0 { vec![t.rows] } else { (1..=most).rev().collect() };
        for n in tries {
            let ys = (mid - height(n) / 2.0, mid + height(n) / 2.0);
            let Some((face, behind)) = xs.first().and_then(|x| self.support.face((x.0 + x.1) / 2.0, mid)) else { continue };
            if xs.iter().all(|x| self.support.flat(face, *x, ys)) {
                let at = (0..n).map(|k| ys.0 + t.edge + f64::from(k) * t.pitch).collect();
                return Ok((face, behind, at, ys));
            }
        }
        Err(format!(
            "the support has no flat face square to beam {} as large as the connection needs; use fewer `rows`, a smaller `leg`, or another kind",
            self.beam
        ))
    }

    /// How far back from its end the beam's web is bolted: its columns of bolts and an edge either side.
    fn lap(&self, t: &ConnectionType) -> Result<f64, String> {
        let lap = 2.0 * t.edge + f64::from(t.columns.max(1) - 1) * t.pitch;
        if lap > self.length {
            return Err(format!(
                "its bolts need {lap:.0} mm of beam {} and it has {:.0}; give the type fewer `columns` or a smaller `pitch`",
                self.beam, self.length
            ));
        }
        Ok(lap)
    }

    /// How far the beam's end is from `face`; why it can't be connected where it runs into it.
    fn gap(&self, face: f64) -> Result<f64, String> {
        if self.mitred {
            let beam = self.beam;
            return Err(format!("beam {beam} is mitred with another beam at its end; give the connection a `gap` to hold it off square"));
        }
        let gap = face - self.reach;
        if gap < -TOL {
            return Err(format!("beam {} runs {:.0} mm into its support; give the connection a `gap` to hold it off", self.beam, -gap));
        }
        Ok(gap)
    }
}

/// The type of name `name`.
fn type_of<'a>(m: &'a Model, name: &str) -> Result<&'a ConnectionType, String> {
    m.types.connection.get(name).ok_or_else(|| format!("there's no connection type `{name}`"))
}

/// Connection `c` worked out as the model is now; why it can't be, if it can't.
pub fn shape(m: &Model, c: &Connection) -> Result<Shape, String> {
    let t = type_of(m, &c.type_name)?;
    match t.kind {
        ConnectionKind::ShearTab => shear_tab(&joint(m, c)?, t, c.side),
        ConnectionKind::ClipAngles => clip_angles(&joint(m, c)?, t),
        ConnectionKind::Seat => seat(&joint(m, c)?, t),
        ConnectionKind::CapPlate | ConnectionKind::BasePlate => column_plate(m, c, t),
    }
}

fn shear_tab(j: &Joint, t: &ConnectionType, side: Side) -> Result<Shape, String> {
    let (web, _) = j.web()?;
    let x = if side == Side::Left { (web.1, web.1 + t.thickness) } else { (web.0 - t.thickness, web.0) };
    let (face, _, rows, ys) = j.rows(t, &[x])?;
    j.gap(face)?;
    let columns = t.columns.max(1);
    let back = j.reach - j.lap(t)?;
    let mut out = Shape::default();
    out.plate("plate", j.axes.slab([back, x.0, ys.0], [face, x.1, ys.1]));
    // The head on the plate's side.
    let (from, way) = if side == Side::Left { (x.1, mul(j.axes.n3(), -1.0)) } else { (x.0, j.axes.n3()) };
    for k in 0..columns {
        for y in &rows {
            let s = j.reach - t.edge - f64::from(k) * t.pitch;
            out.bolt(j.axes.at(s, from, *y), way, t.thickness + web.1 - web.0, t.bolt, PartKind::Bolt);
        }
    }
    Ok(out)
}

fn clip_angles(j: &Joint, t: &ConnectionType) -> Result<Shape, String> {
    let (web, _) = j.web()?;
    let xs = [(web.1, web.1 + t.leg), (web.0 - t.leg, web.0)];
    let (face, behind, rows, ys) = j.rows(t, &xs)?;
    let gap = j.gap(face)?;
    let columns = t.columns.max(1);
    let leg = t.leg.max(gap + j.lap(t)?);
    let mut out = Shape::default();
    for (x, sign) in [(web.1, 1.0), (web.0, -1.0)] {
        let ring = [
            (face - t.thickness, t.thickness),
            (face - leg, t.thickness),
            (face - leg, 0.0),
            (face, 0.0),
            (face, t.leg),
            (face - t.thickness, t.leg),
        ];
        let ring: Vec<P3> = ring.iter().map(|(s, off)| j.axes.at(*s, x + sign * off, ys.0)).collect();
        out.angle(prism(&ring, [0.0, 0.0, ys.1 - ys.0]), ys.1 - ys.0);
    }
    for k in 0..columns {
        for y in &rows {
            let at = j.axes.at(j.reach - t.edge - f64::from(k) * t.pitch, web.0 - t.thickness, *y);
            out.bolt(at, j.axes.n3(), web.1 - web.0 + 2.0 * t.thickness, t.bolt, PartKind::Bolt);
        }
    }
    for (x, sign) in [(web.1, 1.0), (web.0, -1.0)] {
        for y in &rows {
            out.bolt_into(j.axes.at(face - t.thickness, x + sign * (t.leg - t.edge), *y), j.axes.u3(), t, behind);
        }
    }
    Ok(out)
}

fn seat(j: &Joint, t: &ConnectionType) -> Result<Shape, String> {
    let under = -j.t.depth / 2.0;
    let ys = (under - t.leg, under);
    // As wide as the beam, or as much of that as the face is; no narrower than its two bolts need.
    let least = 4.0 * t.bolt;
    let widths: Vec<f64> = match t.width {
        w if w > 0.0 => vec![w],
        _ => (0..).map(|k| j.t.width - 5.0 * f64::from(k)).take_while(|w| *w >= least).take(1000).collect(),
    };
    let fits = widths.into_iter().find_map(|w| {
        let (face, behind) = j.support.face(0.0, (ys.0 + ys.1) / 2.0)?;
        j.support.flat(face, (-w / 2.0, w / 2.0), ys).then_some((w, face, behind))
    });
    let Some((w, face, behind)) = fits else {
        return Err(format!(
            "the support has no flat face under beam {} for a seat {:.0} mm tall and at least {least:.0} wide; use a smaller `leg` or another kind",
            j.beam, t.leg
        ));
    };
    if w < least - TOL {
        return Err(format!(
            "a seat {w:.0} mm wide is too narrow for two bolts {:.0} mm across; give it `width` {least:.0} or more",
            t.bolt
        ));
    }
    if w / 4.0 + t.bolt / 2.0 > j.t.width / 2.0 {
        return Err(format!("the bolts of a seat {w:.0} mm wide miss the flange of beam {}; give it a smaller `width`", j.beam));
    }
    let gap = j.gap(face)?;
    let leg = t.leg.max(gap + 2.0 * t.edge);
    let ring = [
        (face - t.thickness, under - t.thickness),
        (face - leg, under - t.thickness),
        (face - leg, under),
        (face, under),
        (face, under - t.leg),
        (face - t.thickness, under - t.leg),
    ];
    let ring: Vec<P3> = ring.iter().map(|(s, y)| j.axes.at(*s, -w / 2.0, *y)).collect();
    let mut out = Shape::default();
    out.angle(prism(&ring, mul(j.axes.n3(), w)), w);
    for x in [-w / 4.0, w / 4.0] {
        out.bolt_into(j.axes.at(j.reach - t.edge, x, under - t.thickness), [0.0, 0.0, 1.0], t, flange(j.t));
        // What is behind the bolt, not behind the middle, where a column's web stands.
        let y = under - t.leg + t.edge;
        let behind = j.support.face(x, y).map_or(behind, |(_, behind)| behind);
        out.bolt_into(j.axes.at(face - t.thickness, x, y), j.axes.u3(), t, behind);
    }
    Ok(out)
}

/// How thick a beam is over its underside: its bottom flange, or all of it.
fn flange(t: &RunType) -> f64 {
    match &t.profile {
        Some(p) if p.flange > 0.0 && (p.shape != Section::T || p.turned) => p.flange,
        Some(p) if p.thickness > 0.0 => p.thickness,
        _ => t.depth,
    }
}

fn column_plate(m: &Model, c: &Connection, t: &ConnectionType) -> Result<Shape, String> {
    let Some((id, e @ Element::StructuralColumn(col))) = element(m, c.member) else {
        return Err("its member isn't a structural column".into());
    };
    if !crate::walls::column_end_level(m, e, col, t.kind == ConnectionKind::CapPlate) {
        return Err(format!("structural column {id} is cut to a slope at that end; a plate goes on a level one"));
    }
    let (foot, top) = m.column_span(e);
    let e = part(m, id, e, |p| over(m, p, if t.kind == ConnectionKind::BasePlate { foot } else { top }))?;
    let ct = m.column_type(&e).ok_or_else(|| format!("structural column {id} has no type"))?;
    let half = |given: f64, own: f64| if given > 0.0 { given / 2.0 } else { own / 2.0 + t.overhang };
    let (w, d) = (half(t.width, ct.width), half(t.depth, ct.depth));
    if w.min(d) <= t.edge {
        return Err(format!("its plate is too small for bolts {:.0} mm from its edges", t.edge));
    }
    let u = heading(col.angle);
    let mut axes = Axes { o: [col.at.0, col.at.1, foot], u, n: u.perp() };
    let mut out = Shape::default();
    if t.kind == ConnectionKind::BasePlate {
        out.plate("plate", axes.slab([-w, -d, 0.0], [w, d, t.thickness]));
        // Round the plate's edge, down into what the column stands on.
        let (nx, ny) = (t.columns.max(2), t.rows.max(2));
        if [(w, nx), (d, ny)].into_iter().any(|(half, n)| 2.0 * (half - t.edge) < f64::from(n - 1) * ACROSS * t.bolt) {
            return Err(format!(
                "{nx} by {ny} bolts {:.0} mm across don't fit round its plate; give it fewer `rows` and `columns`",
                t.bolt
            ));
        }
        let along = |half: f64, k: u32, n: u32| (half - t.edge) * (2.0 * f64::from(k) / f64::from(n - 1) - 1.0);
        for i in 0..nx {
            for k in 0..ny {
                if i > 0 && i < nx - 1 && k > 0 && k < ny - 1 {
                    continue;
                }
                let at = axes.at(along(w, i, nx), along(d, k, ny), t.thickness);
                if crate::geom::contains(&m.column_outline(&e), P2(at[0], at[1])) && ct.profile.as_ref().is_none_or(|p| p.hollow()) {
                    return Err(format!("a bolt of its base plate is under structural column {id}; give the plate more `overhang`"));
                }
                out.bolt(at, [0.0, 0.0, -1.0], t.thickness + t.embed, t.bolt, PartKind::Anchor);
            }
        }
        return Ok(out);
    }
    let Some(support) = c.support else {
        axes.o[2] = top;
        out.plate("plate", axes.slab([-w, -d, -t.thickness], [w, d, 0.0]));
        return Ok(out);
    };
    // Under the beam: its top at the beam's underside, which is no higher over the column than the plate is thick.
    let Some((bid, b @ Element::Beam(_))) = element(m, support) else {
        return Err("a cap plate's `support` is the beam the column carries".into());
    };
    let b = part(m, bid, b, |p| aside(p, col.at))?;
    let (Some(g), Some(bt)) = (m.run_geom(&b), m.run_type(&b)) else { return Err(format!("beam {bid} has no type")) };
    if !crate::runs::joinable(&g) {
        return Err(format!("beam {bid} slopes; only a level beam takes a connection yet"));
    }
    let under = g.a[2] - bt.depth / 2.0;
    let over = crate::geom::dist_to_segment(col.at, P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1])) <= bt.width / 2.0 + TOL;
    if !over || under - top < -TOL || under - top > t.thickness + TOL {
        return Err(format!(
            "beam {bid} doesn't rest on structural column {id}: its underside is at {under:.0} and the column's top at {top:.0}; its line is to pass over the column, 0 to {:.0} mm above its top",
            t.thickness
        ));
    }
    axes.o[2] = under;
    out.plate("plate", axes.slab([-w, -d, -t.thickness], [w, d, 0.0]));
    let way = (P2(g.b[0], g.b[1]) - P2(g.a[0], g.a[1])).unit();
    // Along the beam's own line, which may pass to one side of the column's middle, and only where there is beam over the plate.
    let along = (col.at - P2(g.a[0], g.a[1])).dot(way);
    let on = P2(g.a[0], g.a[1]) + way * along;
    let beam = Axes { o: [on.0, on.1, under], u: way, n: way.perp() };
    let aside = (col.at - on).length();
    let (s, x) = (w.min(d) - t.edge, bt.width / 4.0);
    if x + aside > w.min(d) - t.edge + TOL {
        return Err(format!("its plate is too narrow to bolt beam {bid} to; give it more `overhang`, `width` or `depth`"));
    }
    let there = |s: f64| along + s >= t.edge && along + s <= g.plan_length() - t.edge;
    if !there(s) && !there(-s) {
        return Err(format!(
            "beam {bid} ends over structural column {id} before the bolts of its cap plate; bring its line further over it"
        ));
    }
    for (s, x) in [(-s, -x), (s, -x), (s, x), (-s, x)].into_iter().filter(|(s, _)| there(*s)) {
        out.bolt_into(beam.at(s, x, -t.thickness), [0.0, 0.0, 1.0], t, flange(bt));
    }
    Ok(out)
}

/// The beam that rests on structural column `member`, as a cap plate of type `type_name` takes it.
fn resting(m: &Model, member: Id, type_name: &str) -> Option<Id> {
    let cap = |beam: Id| Connection {
        type_name: type_name.to_string(),
        member: m.guid(member),
        end: End::Top,
        support: Some(m.guid(beam)),
        side: Side::Left,
        gap: None,
        params: BTreeMap::new(),
    };
    let e = m.elements.get(member)?;
    let (at, top, t) = (e.column()?.at, m.column_span(e).1, type_of(m, type_name).ok()?);
    let mut near = m.wall_index().runs_near(at, top - 1.0, top + t.thickness + 1.0);
    near.sort_unstable();
    near.into_iter().find(|id| matches!(m.elements.get(*id), Some(Element::Beam(_))) && shape(m, &cap(*id)).is_ok())
}

/// Whether what connection `c` joins meets where it says.
pub(crate) fn meets(m: &Model, c: &Connection) -> bool {
    match c.end {
        End::Base | End::Top => shape(m, c).is_ok(),
        // Whatever its end is trimmed to.
        End::Start | End::End => joint(m, &Connection { gap: Some(0.0), ..c.clone() }).is_ok(),
    }
}

/// The least and the most height connection `c` may reach, by its member and its type alone; none where they can't say.
pub(crate) fn heights(m: &Model, c: &Connection) -> Option<(f64, f64)> {
    let (t, (_, e)) = (m.types.connection.get(&c.type_name)?, element(m, c.member)?);
    let (lo, hi) = match c.end {
        End::Start | End::End => m.run_geom(e)?.z_span(),
        End::Base => (m.column_span(e).0, m.column_span(e).0),
        End::Top => (m.column_span(e).1, m.column_span(e).1),
    };
    // A plate, a leg or an anchor past it, and a bolt's head or nut and thread.
    let past = t.leg + 2.0 * t.thickness + t.embed + 2.0 * t.bolt;
    Some((lo - past, hi + past))
}

/// Beam `e`, a copy of element `id`, let go at an end that a connection holds and whose connection isn't among the `copied`.
pub(crate) fn let_go(m: &Model, id: Id, e: &mut Element, copied: &std::collections::BTreeSet<Id>) {
    let Element::Beam(r) = e else { return };
    for (end, extension) in [(End::Start, &mut r.start_extension), (End::End, &mut r.end_extension)] {
        if *extension != 0.0 && holder(m, id, end).is_some_and(|c| !copied.contains(&c)) {
            *extension = 0.0;
        }
    }
}

/// Why a gap can't hold beam `id`, a member of a group, which changes only with it.
fn ungrouped(m: &Model, id: Id) -> Result<(), String> {
    crate::groups::group_of(m, id).map_or(Ok(()), |group| {
        Err(format!("a `gap` holds beam {id}, a member of group {group}: ungroup that, or exclude the beam from it, first"))
    })
}

/// Why elements `ids` can't be members of a group, if they can't: a group's members change with it alone, and a beam held by a
/// connection's gap changes with its support.
pub(crate) fn groupable(m: &Model, ids: &[Id]) -> Result<(), String> {
    let held = |id: &Id| [End::Start, End::End].into_iter().find_map(|end| Some((*id, holder(m, *id, end)?)));
    match ids.iter().find_map(held) {
        Some((beam, by)) => Err(format!("beam {beam} can't be grouped: connection {by} holds its end by a `gap`; delete that first")),
        None => Ok(()),
    }
}

/// The extension beam `c.member` needs at `c.end` for its end to stand `c.gap` clear of its support, where it isn't what it has.
pub(crate) fn extension(m: &Model, c: &Connection) -> Result<Option<(Id, f64)>, String> {
    let Some(gap) = c.gap else { return Ok(None) };
    let j = joint(m, c)?;
    let half = j.t.depth / 2.0;
    let stop = j.support.stop(j.t.width, -half, half).ok_or("its beam doesn't meet its support")?;
    let to = stop - gap;
    Ok(((to - j.extension).abs() > 1e-6).then_some((j.beam, to)))
}

/// Gives beam `id` extension `to` at `end`.
pub(crate) fn extend(m: &mut Model, id: Id, end: End, to: f64) {
    if let Some(Element::Beam(r)) = m.elements.get_mut(id) {
        *(if end == End::Start { &mut r.start_extension } else { &mut r.end_extension }) = to;
    }
}

/// Whether a connection's gap holds beam `id`'s end off its support.
pub(crate) fn holds(m: &Model, id: Id, at_end: bool) -> bool {
    holder(m, id, if at_end { End::End } else { End::Start }).is_some()
}

/// The connection whose gap holds beam `id`'s `end` off its support.
fn holder(m: &Model, id: Id, end: End) -> Option<Id> {
    let g = m.elements.guid(id)?;
    let holds = |x: &Id| matches!(m.elements.get(*x), Some(Element::Connection(c)) if c.member == g && c.end == end && c.gap.is_some());
    m.lookup().referrers(&g).find(holds)
}

/// The beams whose ends the beams among `changed` may trim, as they stand now or stood in `before`.
fn trimmed_by(m: &Model, before: &Model, changed: &std::collections::BTreeSet<Id>) -> std::collections::BTreeSet<Id> {
    let line = |m: &Model, id: &Id| m.elements.get(*id).filter(|e| matches!(e, Element::Beam(_))).and_then(|e| m.run_geom(e));
    let mut out = std::collections::BTreeSet::new();
    for g in changed.iter().flat_map(|id| [line(m, id), line(before, id)]).flatten() {
        let (lo, hi) = g.z_span();
        let around = [g.a[0].min(g.b[0]), g.a[1].min(g.b[1]), g.a[0].max(g.b[0]), g.a[1].max(g.b[1])];
        out.extend(m.wall_index().runs_near_box(around, g.width / 2.0 + TOL, lo, hi));
    }
    out
}

/// Which connections are at each end of a member.
fn by_end(m: &Model, ids: &[Id]) -> std::collections::HashMap<(Guid, End), Vec<Id>> {
    let mut out: std::collections::HashMap<_, Vec<Id>> = std::collections::HashMap::new();
    for id in ids {
        if let Some(Element::Connection(c)) = m.elements.get(*id) {
            out.entry((c.member, c.end)).or_default().push(*id);
        }
    }
    out
}

/// The connection at `end` of `member`, but for `but`.
pub(crate) fn at_end(m: &Model, member: Guid, end: End, but: Option<Id>) -> Option<Id> {
    m.rare(CATEGORY)
        .into_iter()
        .find(|id| Some(*id) != but && matches!(m.elements.get(*id), Some(Element::Connection(c)) if c.member == member && c.end == end))
}

/// The elements `ids` to copy, with the connections between those of them that are joined, and without those that aren't.
pub(crate) fn copied_with(m: &Model, mut ids: Vec<Id>) -> Vec<Id> {
    let all = m.rare(CATEGORY);
    if all.is_empty() {
        return ids;
    }
    let taken: std::collections::BTreeSet<Guid> = ids.iter().filter_map(|id| m.elements.guid(*id)).collect();
    ids.retain(|id| !matches!(m.elements.get(*id), Some(Element::Connection(_))));
    ids.extend(all.into_iter().filter(|id| match m.elements.get(*id) {
        Some(Element::Connection(c)) => taken.contains(&c.member) && c.support.is_none_or(|s| taken.contains(&s)),
        _ => false,
    }));
    ids
}

/// After a command: each beam's end held where its connection holds it; one whose members no longer meet goes, unless it is
/// pinned; and a beam whose connection went is let go. What the reply should tell of, as `{id, note}`.
pub(crate) fn keep(s: &mut crate::engine::Session, before: &Model) -> Result<Vec<serde_json::Value>, String> {
    let (now, was) = (s.model.rare(CATEGORY), before.rare(CATEGORY));
    if now.is_empty() && was.is_empty() {
        return Ok(Vec::new());
    }
    let retyped = s.model.types.connection != before.types.connection;
    let changed = match s.model.changed_since(before) {
        Changed::Ids(ids) => Some(ids),
        Changed::All => None,
    };
    // A level carries all that stands on it.
    let level =
        |id: &Id| [s.model.elements.get(*id), before.elements.get(*id)].into_iter().flatten().any(|e| matches!(e, Element::Level(_)));
    let every = changed.as_ref().is_none_or(|ids| ids.iter().any(level));
    // An end not held by a gap is trimmed to every beam that meets it, not only to its support.
    let trimmed = match &changed {
        Some(ids) if !every && !now.is_empty() => trimmed_by(&s.model, before, &ids.iter().copied().collect()),
        _ => Default::default(),
    };
    let touched: Vec<(Id, Connection)> = now
        .iter()
        .filter_map(|id| match s.model.elements.get(*id) {
            Some(Element::Connection(c)) => Some((*id, c.clone())),
            _ => None,
        })
        .filter(|(id, c)| {
            let hit = |id: Option<Id>| id.is_none_or(|id| changed.as_ref().is_none_or(|ids| ids.contains(&id)));
            every
                || hit(Some(*id))
                || hit(s.model.elements.id(c.member))
                || c.support.is_some_and(|g| hit(s.model.elements.id(g)))
                || (c.gap.is_none() && s.model.elements.id(c.member).is_some_and(|b| trimmed.contains(&b)))
        })
        .collect();
    // Ends let go: held before by a connection that is gone, is elsewhere or holds no more, and as it left them.
    for &id in &was {
        let Some(Element::Connection(old)) = before.elements.get(id) else { continue };
        let holds = |c: &Connection| c.gap.is_some() && c.member == old.member && c.end == old.end;
        if old.gap.is_none() || matches!(s.model.elements.get(id), Some(Element::Connection(c)) if holds(c)) {
            continue;
        }
        let end = |m: &Model| match element(m, old.member) {
            Some((beam, Element::Beam(r))) => Some((beam, if old.end == End::Start { r.start_extension } else { r.end_extension })),
            _ => None,
        };
        if let (Some((beam, now)), Some((_, then))) = (end(&s.model), end(before))
            && now == then
            && now != 0.0
        {
            extend(s.model_mut(), beam, old.end, 0.0);
        }
    }
    if touched.is_empty() {
        return Ok(Vec::new());
    }
    let (mut notes, mut gone) = (Vec::new(), Vec::new());
    let (ends, ends_were) = (by_end(&s.model, &now), by_end(before, &was));
    // Every end set first, then every shape worked out: beams changed in between would have the model indexed again for each.
    let mut worked = Vec::with_capacity(touched.len());
    for (id, c) in touched {
        let other = ends.get(&(c.member, c.end)).and_then(|ids| ids.iter().find(|x| **x != id));
        // A pair a file came with stays, to be put right by hand.
        let came = |other: &Id| ends_were.get(&(c.member, c.end)).is_some_and(|ids| ids.contains(&id) && ids.contains(other));
        if let Some(other) = other.filter(|x| !came(x)) {
            return Err(format!("connections {other} and {id} are at one end of {}; an end has one", s.model.shown(c.member)));
        }
        let why = match extension(&s.model, &c) {
            Ok(Some((beam, to))) => {
                ungrouped(&s.model, beam).map_err(|e| format!("connection {id}: {e}"))?;
                extend(s.model_mut(), beam, c.end, to);
                None
            }
            Ok(None) => None,
            Err(e) => Some(e),
        };
        worked.push((id, c, why));
    }
    for (id, c, why) in worked {
        let Some(why) = why.or_else(|| shape(&s.model, &c).err()) else { continue };
        // One that couldn't be before either was said then.
        let had = before.elements.get(id).and_then(|e| if let Element::Connection(c) = e { Some(c) } else { None });
        let old = had.and_then(|c| shape(before, c).err());
        // Asked of the connection, or of its type, not of what it joins: refused, not deleted.
        if old.is_none() && had.is_some_and(|had| *had != c || retyped) {
            return Err(format!("connection {id}: {why}"));
        }
        if s.model.is_pinned(id) {
            if old.as_ref() != Some(&why) {
                notes.push(serde_json::json!({"id": id, "note": format!("it is pinned, so it stays, not drawn: {why}")}));
            }
        } else if old.is_none() {
            notes.push(serde_json::json!({"id": id, "note": format!("deleted: {why}")}));
            gone.push((id, c));
        }
    }
    if !gone.is_empty() {
        let ids: Vec<Id> = gone.iter().map(|(id, _)| *id).collect();
        match crate::commands::delete_ids(s, &ids) {
            Ok(_) => {
                for (_, c) in gone.iter().filter(|(_, c)| c.gap.is_some()) {
                    if let Some(beam) = s.model.elements.id(c.member) {
                        extend(s.model_mut(), beam, c.end, 0.0);
                    }
                }
            }
            Err(e) => notes.push(serde_json::json!({"note": e})),
        }
    }
    Ok(notes)
}

/// Why connection `c` can't be, if it can't.
pub(crate) fn check(m: &Model, c: &Connection, who: &str) -> Result<(), String> {
    let t = type_of(m, &c.type_name).map_err(|e| format!("{who}: {e}"))?;
    let member = element(m, c.member).map(|(_, e)| e);
    let support = c.support.and_then(|g| element(m, g)).map(|(_, e)| e);
    let fits = match t.kind {
        ConnectionKind::BasePlate => c.end == End::Base && c.support.is_none(),
        ConnectionKind::CapPlate => c.end == End::Top && (c.support.is_none() || matches!(support, Some(Element::Beam(_)))),
        _ => {
            matches!(c.end, End::Start | End::End)
                && matches!(support, Some(Element::Beam(_) | Element::StructuralColumn(_)))
                && c.support != Some(c.member)
        }
    };
    let on =
        if t.kind.on_column() { matches!(member, Some(Element::StructuralColumn(_))) } else { matches!(member, Some(Element::Beam(_))) };
    if !fits || !on {
        return Err(format!(
            "{who}: a {} is {}",
            t.kind.word(),
            match t.kind {
                ConnectionKind::BasePlate => "at the `base` of a structural column, with no `support`",
                ConnectionKind::CapPlate => "at the `top` of a structural column, its `support` the beam over it or none",
                _ => "at the `start` or `end` of a beam, its `support` another beam or a structural column",
            }
        ));
    }
    if let Some(g) = c.gap
        && (!(0.0..=MAX_GAP).contains(&g) || t.kind.on_column())
    {
        return Err(format!("{who}: `gap` holds a beam's end 0 to {MAX_GAP} mm off its support, and a column's plate has none; not {g}"));
    }
    Ok(())
}

/// Why connection type `t` can't be, if it can't.
pub(crate) fn check_type(who: &str, t: &ConnectionType) -> Result<(), String> {
    let angle = matches!(t.kind, ConnectionKind::ClipAngles | ConnectionKind::Seat);
    for (what, v, needed) in [
        ("thickness", t.thickness, true),
        ("bolt", t.bolt, true),
        ("pitch", t.pitch, true),
        ("edge", t.edge, true),
        ("leg", t.leg, angle),
        ("embed", t.embed, true),
        ("width", t.width, false),
        ("depth", t.depth, false),
        ("overhang", t.overhang, false),
    ] {
        if !v.is_finite() || !(0.0..=MAX_SIZE).contains(&v) || (needed && v < 1.0) {
            return Err(format!("{who}: its `{what}` is {} to {MAX_SIZE} mm, not {v}", if needed { 1 } else { 0 }));
        }
    }
    if t.rows > MAX_BOLTS || t.columns > MAX_BOLTS {
        return Err(format!("{who}: up to {MAX_BOLTS} `rows` and `columns` of bolts"));
    }
    // Nothing of one bolt over another or over an edge.
    if t.pitch < ACROSS * t.bolt || t.edge < 0.5 * t.bolt {
        return Err(format!("{who}: bolts {} mm across need more `pitch` than {} or more `edge` than {}", t.bolt, t.pitch, t.edge));
    }
    if angle && t.leg < t.thickness + t.edge {
        return Err(format!("{who}: a `leg` of {} mm leaves no room for bolts {} mm from its edge", t.leg, t.edge));
    }
    Ok(())
}

/// Why the project's connection types can't be, if they can't.
pub(crate) fn check_types(m: &Model) -> Result<(), String> {
    for (name, t) in &m.types.connection {
        let who = format!("connection type `{name}`");
        check_type(&who, t)?;
        if !t.material.is_empty() && !m.materials.contains_key(&t.material) {
            return Err(format!("{who}: material `{}` isn't in the library; add it with `material`", t.material));
        }
    }
    Ok(())
}

/// The ends of beam `g` nearest `p` first: the one a second pick means.
pub(crate) fn nearer(g: &Geom, p: P2) -> End {
    if p.dist(P2(g.a[0], g.a[1])) <= p.dist(P2(g.b[0], g.b[1])) { End::Start } else { End::End }
}

/// The outlines of part `solid` seen from above: of an upright one its section, an angle's with its corner; of one that lies, all it
/// covers.
pub(crate) fn seen_from_above(solid: &[[P3; 3]]) -> Vec<Vec<P2>> {
    let points = || solid.iter().flatten();
    let (lo, hi) = points().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
    if points().all(|p| p[2] - lo < TOL || hi - p[2] < TOL) {
        return crate::family::views::plan_cut_outlines(solid, (lo + hi) / 2.0);
    }
    vec![crate::geom::hull(points().map(|p| P2(p[0], p[1])).collect::<Vec<_>>())]
}
