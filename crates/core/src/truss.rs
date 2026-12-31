//! Trusses: one element on a line in plan, from the outside face of one bearing to the outside face of the other, of a type
//! that says how its webs go and what its pieces are cut from. It keeps its line, the height it bears at and the roof it takes
//! its top from; the rest is worked out whenever it is asked for, as the framing of a wall is, so it follows its roof.
//!
//! It is worked out in three steps, and only the last knows what the truss is made of. The first two are told what they need of
//! it: how far under the roof the top chord keeps, how deep each section is and where its working line runs.
//! 1. its outline ([`outline`]): the line its top chord keeps under, and the height it bears at;
//! 2. its layout ([`layout`]): the joints and the bars between them, its webs as its type's family draws them;
//! 3. its pieces ([`wood`]): each bar as it is cut, a flat piece of lumber in the truss's plane.
//!
//! It is drawing and layout, for a framing plan and its schedule: no loads, no plates and no design values. What can't be
//! built as asked is said in its `notes`, never refused, so no edit of a roof fails for a truss under it.
//!
//! A truss is no framing system of stored members ([`crate::model::FramingMember`]): those are square-ended boxes that stay as they were
//! made until they are made again, and its pieces are cut to each other and follow the roof at once. It shares their roles and
//! their keys.
//!
//! In its own plane a point is `P2(s, z)`: `s` along its line from its start, `z` its height, both mm.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::family::Family;
use crate::framing::Role;
use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{Element, MAX_TEXT, Model, TOL};
use crate::view3d::P3;

pub mod layout;
pub mod outline;
pub mod place;
pub mod starters;
pub mod wood;

pub use layout::Bar;
pub use outline::Outline;

/// The most trusses side by side as one girder.
pub const MAX_PLIES: u32 = 12;
/// The least and the most a piece measures across or deep, mm.
pub const SIZES: (f64, f64) = (10.0, 1000.0);
/// The shortest and the longest a chord may be asked to run between two joints, mm.
pub const PANELS: (f64, f64) = (300.0, 20_000.0);
/// The highest a truss with no roof may be told to stand, and the farthest its tails may go, mm.
pub const TALLEST: f64 = 100_000.0;
/// The shortest a truss's line may be, mm.
pub const SHORTEST: f64 = 300.0;

/// What a truss's pieces of a role are cut from: `width` across the truss, `depth` in its plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub width: f64,
    pub depth: f64,
    /// What a framing plan calls it (`2x4`); none, its size as sawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Text the engineer gives, never a table of design values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub species: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    /// How heavy it is, kg/m³; none, its material's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<f64>,
}

impl Section {
    /// How far its working line runs from its outer edge, mm: a sawn piece's middle.
    pub fn working(&self) -> f64 {
        self.depth / 2.0
    }

    /// What a plan and a schedule call it: `2x4`, or its size as sawn.
    pub fn called(&self) -> String {
        self.size.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{:.0} x {:.0}", self.width, self.depth))
    }

    /// Sawn lumber `width` by `depth`, called `size`, of `material`.
    pub fn lumber(width: f64, depth: f64, size: &str, material: &str) -> Section {
        Section { width, depth, size: Some(size.into()), material: material.into(), species: None, grade: None, density: None }
    }
}

/// What a truss is made of, which says how its bars become pieces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Construction {
    /// Sawn lumber, one thickness wide, in one plane.
    #[default]
    Wood,
}

/// A truss type: the family that draws its webs, and what its top chords, its bottom chord and its webs are cut from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrussType {
    #[serde(default, skip_serializing_if = "is_wood")]
    pub construction: Construction,
    /// The truss family its webs are drawn in ([`crate::family::truss`]), and which of its types.
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub family_type: String,
    /// What a file of format 81 or 82 says in place of a family, one of the program's four layouts then: read, and turned into the family
    /// ([`starters::of_layouts`]).
    #[serde(default, skip_serializing)]
    pub layout: Option<String>,
    /// The longest a panel is that the family's repeated webs are laid in, mm: how many panels a Howe or a Pratt has.
    pub panel: f64,
    pub top_chord: Section,
    pub bottom_chord: Section,
    pub web: Section,
}

impl TrussType {
    /// What its pieces of `role` are cut from.
    pub fn section(&self, role: Role) -> &Section {
        match role {
            Role::TopChord => &self.top_chord,
            Role::BottomChord => &self.bottom_chord,
            _ => &self.web,
        }
    }

    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let TrussType { construction: _, family, family_type, layout: _, panel: _, top_chord, bottom_chord, web } = self;
        crate::library::family_and_type(family, family_type, &mut |k, n| f(crate::names::Slot::on("family"), k, n));
        for x in [top_chord, bottom_chord, web] {
            let Section { width: _, depth: _, size: _, material, species: _, grade: _, density: _ } = x;
            crate::names::material(material, crate::names::Slot::MATERIAL, f);
        }
    }
}

fn is_wood(c: &Construction) -> bool {
    *c == Construction::Wood
}

/// A whole number, `2` or `2.0`: a window's field and a script's sum write the second.
fn whole<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let n = f64::deserialize(d)?;
    if n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n) {
        Ok(n as u32)
    } else {
        Err(serde::de::Error::custom(format!("{n} isn't a whole number")))
    }
}

fn one() -> u32 {
    1
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A truss of type `type_name` from `start` to `end`, the two ends of its bottom chord, its overhangs apart; its plies stand
/// side by side about that line. Where a wall holds it up, an end is on the wall's outside face, but that is the tool's doing: a
/// truss knows no wall. It bears `offset` mm above `level`, a height of its own: its walls don't rise when its roof does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Truss {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    pub start: P2,
    pub end: P2,
    /// The roof its top keeps to the underside of; none, it is a gable `height` high.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach_top: Option<Guid>,
    /// How high its peak stands over its bearing, mm, where it is on no roof.
    pub height: f64,
    /// How far its top chords run past its start, and never past the roof's edge; none, to that edge, and not at all with no roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang_start: Option<f64>,
    /// The same past its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang_end: Option<f64>,
    /// How many alike stand side by side, as a girder's.
    #[serde(default = "one", deserialize_with = "whole", skip_serializing_if = "is_one")]
    pub plies: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

impl Truss {
    /// A plain one from `start` to `end`, bearing at `level`: on no roof, its slopes 6 in 12.
    pub fn plain(level: Guid, start: P2, end: P2) -> Truss {
        Truss {
            type_name: DEFAULT_TYPE.into(),
            level,
            offset: 0.0,
            start,
            end,
            attach_top: None,
            height: (start.dist(end) / 4.0 * 100.0).round() / 100.0,
            overhang_start: None,
            overhang_end: None,
            plies: 1,
            mark: String::new(),
            params: BTreeMap::new(),
        }
    }

    /// How long its line is, mm: from outside to outside of its bearings.
    pub fn span(&self) -> f64 {
        self.start.dist(self.end)
    }

    /// The way its line runs.
    pub fn along(&self) -> P2 {
        (self.end - self.start).unit()
    }

    /// The plan point `s` along its line and `across` to its left.
    pub fn at(&self, s: f64, across: f64) -> P2 {
        let u = self.along();
        self.start + u * s + u.perp() * across
    }
}

/// One of a truss's pieces, in one of its plies: what a body hands on to drawings, schedules and IFC. Its section is its type's
/// for its role ([`TrussType::section`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// What it is for as long as the layout keeps it: `top_chord/0`, `bottom_chord/0`, `web/s1`, `end_post/e`.
    pub key: String,
    pub role: Role,
    /// Its working line, from joint to joint.
    pub axis: [P2; 2],
    /// Its outline as cut, counter-clockwise.
    pub ring: Vec<P2>,
    /// How long it is cut, mm: from its first corner to its last, along it.
    pub length: f64,
}

/// A truss worked out as the model is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub outline: Outline,
    /// One ply's pieces; every ply has the same.
    pub pieces: Vec<Piece>,
    /// What isn't as asked, and what to do about it.
    pub notes: Vec<String>,
}

impl Shape {
    /// How low and how high it reaches, mm.
    pub fn heights(&self) -> (f64, f64) {
        let all = self.pieces.iter().flat_map(|p| p.ring.iter().map(|q| q.1));
        all.fold((f64::MAX, f64::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)))
    }
}

/// The Fink a new project has, 2x4 (38 x 89) throughout, in the project's timber.
pub const DEFAULT_TYPE: &str = "Fink 2x4";

/// The type a new project has.
pub(crate) fn default_type(m: &Model) -> TrussType {
    let timber = m.language.word("Timber");
    let material = if m.materials.contains_key(timber) { timber } else { "" };
    let lumber = || Section::lumber(38.0, 89.0, "2x4", material);
    TrussType {
        construction: Construction::Wood,
        family: m.language.word(starters::LAYOUTS[1].1).to_string(),
        family_type: starters::TYPE.into(),
        layout: None,
        panel: 2400.0,
        top_chord: lumber(),
        bottom_chord: lumber(),
        web: lumber(),
    }
}

/// Truss `t` worked out as the model is now; why it can't be, if it can't.
pub fn shape(m: &Model, t: &Truss) -> Result<Shape, String> {
    let ty = m.types.truss.get(&t.type_name).ok_or("it has no type")?;
    let family = m.families.get(&ty.family).ok_or("its type's truss family isn't in the project")?;
    made(t, ty, family, bearing(m, t), under(m, t).as_deref(), m.units)
}

/// The height `t` bears at.
pub fn bearing(m: &Model, t: &Truss) -> f64 {
    m.elevation(t.level) + t.offset
}

/// The slopes of the roof `t` is under, from below; none where it is under none.
fn under(m: &Model, t: &Truss) -> Option<Arc<Result<outline::Under, String>>> {
    let id = m.elements.id(t.attach_top?)?;
    let Some(Element::Roof(r)) = m.elements.get(id) else { return None };
    Some(m.derived.roof_under(m, id, || m.roof_faces(r)))
}

fn made(
    t: &Truss,
    ty: &TrussType,
    family: &Family,
    bearing: f64,
    under: Option<&Result<outline::Under, String>>,
    units: crate::units::Units,
) -> Result<Shape, String> {
    let outline = outline::of(t, ty, bearing, under, 0.0)?;
    let mut notes = outline.notes(units);
    let laid = layout::lay(ty, family, &outline);
    notes.extend(laid.notes);
    let pieces = match ty.construction {
        Construction::Wood => wood::pieces(ty, &outline, &laid.bars),
    };
    if pieces.is_empty() {
        return Err("there is no room for its chords under its roof: raise the roof or lower the truss".into());
    }
    Ok(Shape { outline, pieces, notes })
}

/// What a truss takes of its family: its webs, and what their formulas read.
#[derive(Clone, PartialEq)]
struct Webs(Vec<crate::family::truss::Web>, Vec<crate::family::Parameter>, Option<BTreeMap<String, serde_json::Value>>);

impl Webs {
    fn of(f: &Family, type_name: &str) -> Webs {
        Webs(f.webs.clone(), f.parameters.clone(), f.types.get(type_name).cloned())
    }

    /// Whether `f` draws them still.
    fn hold(&self, f: &Family, type_name: &str) -> bool {
        self.0 == f.webs && self.1 == f.parameters && self.2.as_ref() == f.types.get(type_name)
    }
}

/// All a truss's shape is worked out from, and the shape: it holds as long as they do, whatever else the project changes.
pub(crate) struct Kept {
    truss: Truss,
    ty: TrussType,
    webs: Webs,
    bearing: f64,
    units: crate::units::Units,
    under: Option<Arc<Result<outline::Under, String>>>,
    shape: Arc<Result<Shape, String>>,
}

/// Truss `id` worked out, and kept until it, its type, its roof's slopes or the height it bears at change; none where it isn't a
/// truss or has no type.
pub fn worked(m: &Model, id: Id) -> Option<Arc<Result<Shape, String>>> {
    let Some(Element::Truss(t)) = m.elements.get(id) else { return None };
    let ty = m.types.truss.get(&t.type_name)?;
    let family = m.families.get(&ty.family)?;
    let (at, under) = (bearing(m, t), under(m, t));
    let holds = |k: &Kept| {
        k.truss == *t
            && k.ty == *ty
            && k.webs.hold(family, &ty.family_type)
            && k.bearing == at
            && k.units == m.units
            && k.under.as_deref() == under.as_deref()
    };
    Some(m.derived.truss(
        id,
        holds,
        |k| Arc::clone(&k.shape),
        || Kept {
            truss: t.clone(),
            ty: ty.clone(),
            webs: Webs::of(family, &ty.family_type),
            bearing: at,
            units: m.units,
            shape: Arc::new(made(t, ty, family, at, under.as_deref(), m.units)),
            under: under.clone(),
        },
    ))
}

/// What is to be said of truss `id`: why it can't be drawn, or what isn't as asked.
pub fn notes(m: &Model, id: Id) -> Vec<String> {
    match worked(m, id).as_deref() {
        Some(Ok(shape)) => shape.notes.clone(),
        Some(Err(why)) => vec![why.clone()],
        None => Vec::new(),
    }
}

/// The trusses a command on `before` left with something to say that they hadn't, as `{id, note}`: a roof lowered onto them.
pub(crate) fn said(m: &Model, before: &Model) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for id in m.rare("truss") {
        let now = notes(m, id);
        if now.is_empty() || matches!(before.elements.get(id), Some(Element::Truss(_))) && notes(before, id) == now {
            continue;
        }
        out.push(serde_json::json!({"id": id, "note": now.join("; ")}));
    }
    out
}

/// Where each of `t`'s plies has its middle, across its line, `width` wide each: side by side about it.
pub(crate) fn plies(t: &Truss, width: f64) -> impl Iterator<Item = f64> {
    let n = f64::from(t.plies);
    (0..t.plies).map(move |i| (f64::from(i) - (n - 1.0) / 2.0) * width)
}

/// How far apart `ty`'s plies stand: as far as its widest piece.
pub(crate) fn ply_width(ty: &TrussType) -> f64 {
    ty.top_chord.width.max(ty.bottom_chord.width).max(ty.web.width)
}

/// Every piece of every ply of `t` as a closed solid facing out, with its role.
pub fn solids(ty: &TrussType, t: &Truss, shape: &Shape) -> Vec<(Role, Vec<[P3; 3]>)> {
    let lift = |q: P2, across: f64| {
        let p = t.at(q.0, across);
        [p.0, p.1, q.1]
    };
    let mut out = Vec::new();
    for middle in plies(t, ply_width(ty)) {
        for piece in &shape.pieces {
            let half = ty.section(piece.role).width / 2.0;
            // From its left side its outline goes round clockwise, `s` running to the right of whoever looks from there.
            let (left, right) = (middle + half, middle - half);
            let ring = &piece.ring;
            let mut tris: Vec<[P3; 3]> = Vec::with_capacity(ring.len() * 4);
            for [a, b, c] in geom::triangulate(ring) {
                let (Some(a), Some(b), Some(c)) = (ring.get(a), ring.get(b), ring.get(c)) else { continue };
                tris.push([lift(*a, right), lift(*b, right), lift(*c, right)]);
                tris.push([lift(*a, left), lift(*c, left), lift(*b, left)]);
            }
            for (a, b) in geom::ring_edges(ring) {
                let [ar, br, al, bl] = [lift(a, right), lift(b, right), lift(a, left), lift(b, left)];
                tris.extend([[ar, bl, br], [ar, al, bl]]);
            }
            out.push((piece.role, tris));
        }
    }
    out
}

/// What `t` covers in plan, a rectangle for each ply: its tails too.
pub fn plan(ty: &TrussType, t: &Truss, shape: &Shape) -> Vec<Vec<P2>> {
    let [s0, s1] = shape.outline.reach();
    let half = ply_width(ty) / 2.0;
    let ring = |a: f64| vec![t.at(s0, a - half), t.at(s1, a - half), t.at(s1, a + half), t.at(s0, a + half)];
    plies(t, 2.0 * half).map(ring).collect()
}

/// The middle line of each of `t`'s plies in plan, its tails too.
pub fn sticks(ty: &TrussType, t: &Truss, shape: &Shape) -> Vec<[P2; 2]> {
    let [s0, s1] = shape.outline.reach();
    plies(t, ply_width(ty)).map(|a| [t.at(s0, a), t.at(s1, a)]).collect()
}

/// Pieces alike: the role, the section and the length to the millimetre, and how many there are in all of the truss's plies.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cut {
    pub role: Role,
    pub section: [f64; 2],
    pub length: f64,
    pub count: usize,
}

/// What `t` is cut from, its longest pieces of each role first.
pub fn cut_list(ty: &TrussType, t: &Truss, shape: &Shape) -> Vec<Cut> {
    let mut rows: BTreeMap<(Role, std::cmp::Reverse<i64>), usize> = BTreeMap::new();
    for p in &shape.pieces {
        *rows.entry((p.role, std::cmp::Reverse(p.length.round() as i64))).or_insert(0) += t.plies as usize;
    }
    rows.into_iter()
        .map(|((role, length), count)| {
            let x = ty.section(role);
            Cut { role, section: [x.width, x.depth], length: length.0 as f64, count }
        })
        .collect()
}

/// How much wood truss `t` has, mm³, all its plies.
pub fn volume(ty: &TrussType, t: &Truss, shape: &Shape) -> f64 {
    shape.pieces.iter().map(|p| geom::area(&p.ring).abs() * ty.section(p.role).width).sum::<f64>() * f64::from(t.plies)
}

/// How heavy truss `t` is, kg, all its plies; none where a section's weight isn't known.
pub fn mass(m: &Model, ty: &TrussType, t: &Truss, shape: &Shape) -> Option<f64> {
    let one = shape.pieces.iter().try_fold(0.0, |sum, p| {
        let x = ty.section(p.role);
        let density = x.density.or_else(|| m.materials.get(&x.material).map(|y| y.density)).filter(|d| *d > 0.0)?;
        Some(sum + geom::area(&p.ring).abs() * x.width / 1e9 * density)
    })?;
    Some(one * f64::from(t.plies))
}

/// Truss `t` taken off its roof as the model is now: a gable as high, its tails as long, so it stands as near as it did.
pub(crate) fn detached(m: &Model, t: &Truss) -> Truss {
    let mut t = t.clone();
    if let Ok(shape) = shape(m, &t) {
        let round = |x: f64| (x * 100.0).round() / 100.0;
        t.height = round(shape.outline.height());
        [t.overhang_start, t.overhang_end] = shape.outline.overhangs().map(|x| Some(round(x)));
    }
    t.attach_top = None;
    t
}

/// The trusses under a roof of `gone`, each as it stands off it.
pub(crate) fn unroofed(m: &Model, gone: &std::collections::BTreeSet<Guid>) -> Vec<(Id, Truss)> {
    m.rare("truss")
        .into_iter()
        .filter(|id| !gone.contains(&m.guid(*id)))
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Truss(t)) if t.attach_top.is_some_and(|g| gone.contains(&g)) => Some((id, detached(m, t))),
            _ => None,
        })
        .collect()
}

/// Why truss `t` can't be, if it can't. A roof it doesn't fit under is a note, not a refusal ([`shape`]).
pub(crate) fn check(m: &Model, t: &Truss, who: &str) -> Result<(), String> {
    if !m.types.truss.contains_key(&t.type_name) {
        let names: Vec<&str> = m.types.truss.keys().map(String::as_str).collect();
        return Err(format!("{who}: there's no truss type `{}` (there are: {})", t.type_name, names.join(", ")));
    }
    if m.level(t.level).is_none() {
        return Err(format!("{who}: its `level` isn't a level"));
    }
    if let Some(g) = t.attach_top
        && !matches!(m.elements.get(g), Some(Element::Roof(_)))
    {
        return Err(format!("{who}: its `attach_top` isn't a roof; give null for none"));
    }
    crate::model::point(&format!("{who} start"), t.start)?;
    crate::model::point(&format!("{who} end"), t.end)?;
    crate::model::coord(&format!("{who} offset"), t.offset)?;
    if t.span() < SHORTEST {
        return Err(format!("{who}: it is {:.0} mm from start to end; a truss is {SHORTEST} mm or longer", t.span()));
    }
    if !t.height.is_finite() || t.height <= TOL || t.height > TALLEST {
        return Err(format!("{who}: its `height`, from its bearing to its peak, must be more than 0 and up to {TALLEST} mm"));
    }
    for (key, x) in [("overhang_start", t.overhang_start), ("overhang_end", t.overhang_end)] {
        if x.is_some_and(|x| !(0.0..=TALLEST).contains(&x)) {
            return Err(format!("{who}: its `{key}` is 0 to {TALLEST} mm, or null for the roof's edge"));
        }
    }
    if !(1..=MAX_PLIES).contains(&t.plies) {
        return Err(format!("{who}: it has 1 to {MAX_PLIES} plies, not {}", t.plies));
    }
    if t.mark.len() > MAX_TEXT {
        return Err(format!("{who}: `mark` is up to {MAX_TEXT} bytes"));
    }
    Ok(())
}

/// Why the project's truss types can't be, if they can't.
pub(crate) fn check_types(m: &Model) -> Result<(), String> {
    for (name, t) in &m.types.truss {
        let who = format!("truss type `{name}`");
        let family = m
            .families
            .get(&t.family)
            .ok_or_else(|| format!("{who}: there's no family `{}`; load a truss family (`category: truss`) first", t.family))?;
        if !family.is_truss() {
            return Err(format!("{who}: `{}` isn't a truss family (`category: truss`)", t.family));
        }
        if !family.types.contains_key(&t.family_type) {
            let names: Vec<&str> = family.types.keys().map(String::as_str).collect();
            return Err(format!("{who}: family `{}` has no type `{}` (there are: {})", t.family, t.family_type, names.join(", ")));
        }
        if !t.panel.is_finite() || !(PANELS.0..=PANELS.1).contains(&t.panel) {
            return Err(format!("{who}: its `panel` is {} to {} mm, not {}", PANELS.0, PANELS.1, t.panel));
        }
        for (what, x) in [("top chord", &t.top_chord), ("bottom chord", &t.bottom_chord), ("web", &t.web)] {
            for (side, v) in [("width", x.width), ("depth", x.depth)] {
                if !v.is_finite() || !(SIZES.0..=SIZES.1).contains(&v) {
                    return Err(format!("{who}: its {what}'s {side} is {} to {} mm, not {v}", SIZES.0, SIZES.1));
                }
            }
            if x.density.is_some_and(|d| !d.is_finite() || d <= 0.0 || d > 30_000.0) {
                return Err(format!("{who}: its {what}'s density is over 0 and up to 30000 kg/m³"));
            }
            if !x.material.is_empty() && !m.materials.contains_key(&x.material) {
                return Err(format!("{who}: its {what}'s material `{}` isn't in the library; add it with `material`", x.material));
            }
            for text in [&x.size, &x.species, &x.grade].into_iter().flatten() {
                if text.len() > MAX_TEXT {
                    return Err(format!("{who}: its {what}'s size, species and grade are up to {MAX_TEXT} bytes each"));
                }
            }
        }
    }
    Ok(())
}
