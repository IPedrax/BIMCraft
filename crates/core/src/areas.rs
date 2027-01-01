//! Areas: a building's square footage, measured on area plans ([area plans](../../../docs/areas/area-plans.md)).
//!
//! An [`AreaSet`] is one way to measure a building (Gross Building, Rentable). On a level it has [`AreaLine`]s, drawn as detail
//! lines are or taken from walls' faces, and [`Area`]s, each placed at a point: an area is the smallest loop of its set's lines
//! round its point, less the islands inside, found as rooms' are ([`geom::faces`]) but among the area lines alone, never walls. An
//! [`AreaType`] says which set an area is in, the colour it is filled with and the group it is totalled in; an area's name is free.
//!
//! What is shown of an area is rounded in one place ([`rounded`], [`total`]): each area is rounded, and a name's row and every
//! total add the rounded numbers, so a printed column adds up.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::curves::Curve;
use crate::geom::{self, P2, Region};
use crate::language::Language;
use crate::model::{Element, Guid, Id, MAX_TEXT, Model, TOL, Unbound};
use crate::walls::{self, Axis, Face};
use bimcraft_i18n::msg;

mod follow;
mod look;
pub(crate) use follow::{
    by_changed_lines, carried_areas, carried_drawn, follow, kept_loops, label_clear, labels_back_in, lines_changed, turned_ties,
    walls_changed,
};
pub use look::{Look, LoopAt, Side, Strip, WallLines, gone_together, names, plans};

/// The most area sets a project has.
pub const MAX_SETS: usize = 32;
/// The most area types a project has.
pub const MAX_TYPES: usize = 512;
/// The most area lines a set has on one level.
pub const MAX_LINES: usize = 5_000;

/// The farthest a line runs on to meet another, and the longest step between two walls' faces that is closed, mm.
const MAX_STEP: f64 = 1_500.0;

/// The face a set's lines take from a wall, unless a command says another: the outside of its studs.
const OUTSIDE_OF_STUDS: Face = Face::ExteriorCore;

/// One way to measure a building, with area lines, areas, area types and area plans of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaSet {
    /// The face its lines take from walls, `exterior` being the side that faces out of the building.
    #[serde(default = "outside_of_studs", with = "face_name")]
    pub face: Face,
    /// Whether it is the set sheets read: the Area Summary's, unless told another. One set at most.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sheet: bool,
}

/// A kind of area: the set it is in, the colour its areas are filled with and the group they are totalled in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaType {
    pub set: String,
    pub color: [u8; 3],
    pub group: String,
}

/// What an area line was taken from: a wall, one of its faces, and how far out from that face it is, mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picked {
    pub wall: Guid,
    #[serde(with = "face_name")]
    pub face: Face,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
}

/// A line that bounds the areas of `set` on `level`, and nothing else. In a file it is one flat object: its level, its set
/// and its curve's fields, as a detail line is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawAreaLine", into = "RawAreaLine")]
pub struct AreaLine {
    pub level: Guid,
    pub set: String,
    pub curve: Curve,
    pub picked: Option<Picked>,
}

crate::curve_struct! {
    /// An area line as a file holds it.
    RawAreaLine {
        level: Guid,
        set: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picked: Option<Picked>,
    }
}

impl TryFrom<RawAreaLine> for AreaLine {
    type Error = String;
    fn try_from(r: RawAreaLine) -> Result<AreaLine, String> {
        Ok(AreaLine { curve: r.fields().curve()?, level: r.level, set: r.set, picked: r.picked })
    }
}

impl From<AreaLine> for RawAreaLine {
    fn from(l: AreaLine) -> RawAreaLine {
        let mut r = RawAreaLine { level: l.level, set: l.set, picked: l.picked, ..RawAreaLine::default() };
        r.set(&l.curve);
        r
    }
}

/// An area: what the loop of its set's area lines round `point` covers. Its set is its type's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub level: Guid,
    pub name: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub point: P2,
    /// Where its label is, where that isn't at `point`: a label dragged across a line leaves the area in its loop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<P2>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comments: String,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

fn outside_of_studs() -> Face {
    OUTSIDE_OF_STUDS
}

/// A wall's face in a file: its name, as a command takes it.
mod face_name {
    use super::Face;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(f: &Face, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(f.named())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Face, D::Error> {
        let s = String::deserialize(d)?;
        Face::parse(&s).ok_or_else(|| D::Error::custom(face_error(&s)))
    }

    pub fn face_error(s: &str) -> String {
        format!("a face is {}, not `{s}`", Face::ALL.map(Face::named).join(", "))
    }
}

pub(crate) use face_name::face_error;

/// The area sets a project starts with, named in `language`.
pub fn sets(language: Language) -> BTreeMap<String, AreaSet> {
    [(msg!("Gross Building"), true), (msg!("Rentable"), false)]
        .into_iter()
        .map(|(n, sheet)| (language.word(n).to_string(), AreaSet { face: OUTSIDE_OF_STUDS, sheet }))
        .collect()
}

/// The area types a project starts with, named in `language`: a house's under Gross Building, two under Rentable.
pub fn types(language: Language) -> BTreeMap<String, AreaType> {
    let (gross, rentable) = (msg!("Gross Building"), msg!("Rentable"));
    let (livable, other, common) = (msg!("Livable"), msg!("Other"), msg!("Common"));
    [
        (livable, gross, [205, 225, 242], livable),
        (msg!("Garage"), gross, [224, 224, 224], other),
        (msg!("Patio"), gross, [214, 234, 205], other),
        (msg!("Porch"), gross, [247, 229, 200], other),
        (rentable, rentable, [205, 225, 242], rentable),
        (common, rentable, [232, 220, 240], common),
    ]
    .into_iter()
    .map(|(n, set, color, group)| {
        (language.word(n).to_string(), AreaType { set: language.word(set).to_string(), color, group: language.word(group).to_string() })
    })
    .collect()
}

pub fn default_sets() -> BTreeMap<String, AreaSet> {
    sets(Language::English)
}

pub fn default_types() -> BTreeMap<String, AreaType> {
    types(Language::English)
}

/// Whether `m` has areas of its own: sets or types other than the English starters a file without any is read with, or an
/// area, an area line or an area plan, which name theirs.
pub(crate) fn used(m: &Model) -> bool {
    m.area_sets != default_sets()
        || m.area_types != default_types()
        || m.elements.values().any(|e| match e {
            Element::Area(_) | Element::AreaLine(_) => true,
            Element::PlanView(v) => v.area_set.is_some(),
            _ => false,
        })
}

/// The set a command works in when it names none: the one sheets read, else the first.
pub fn default_set(m: &Model) -> Option<&str> {
    m.area_sets.iter().find(|(_, s)| s.sheet).or_else(|| m.area_sets.iter().next()).map(|(n, _)| n.as_str())
}

/// The set area plan `key` shows, a dependent view's its parent's; none for a view that is no area plan.
pub fn set_shown(m: &Model, key: Guid) -> Option<&str> {
    match m.elements.get(m.plan_source(key)) {
        Some(Element::PlanView(v)) => v.area_set.as_deref(),
        _ => None,
    }
}

/// Whether plan `key` draws element `id`, as far as areas go: an area is drawn on its level's area plans of its set, and on no other plan.
/// So is what tags it.
pub(crate) fn drawn_in(m: &Model, key: Guid, id: Id) -> bool {
    match m.elements.get(id) {
        Some(Element::Area(a)) => {
            let set = set_shown(m, key);
            set.is_some() && a.set(m) == set && m.plan_level(key).is_some_and(|l| m.guid(l) == a.level)
        }
        _ => true,
    }
}

impl Area {
    /// The set it is in: its type's.
    pub fn set<'m>(&self, m: &'m Model) -> Option<&'m str> {
        m.area_types.get(&self.type_name).map(|t| t.set.as_str())
    }
}

/// An error saying what to fix, unless the project's area sets and types are sound.
pub(crate) fn check(m: &Model) -> Result<(), String> {
    if m.area_sets.len() > MAX_SETS {
        return Err(format!("the project has {} area sets; it holds up to {MAX_SETS}", m.area_sets.len()));
    }
    if m.area_types.len() > MAX_TYPES {
        return Err(format!("the project has {} area types; it holds up to {MAX_TYPES}", m.area_types.len()));
    }
    for n in m.area_sets.keys() {
        name(&format!("area set `{n}`"), "name", n)?;
    }
    let mut read = m.area_sets.iter().filter(|(_, s)| s.sheet).map(|(n, _)| n);
    if let (Some(a), Some(b)) = (read.next(), read.next()) {
        return Err(format!("area sets `{a}` and `{b}` are both marked as the one sheets read: mark one"));
    }
    for (n, t) in &m.area_types {
        let who = format!("area type `{n}`");
        name(&who, "name", n)?;
        name(&who, "group", &t.group)?;
        if !m.area_sets.contains_key(&t.set) {
            return Err(format!("{who}: there's no area set `{}`", t.set));
        }
    }
    Ok(())
}

/// An error unless `text`, the `what` of `who`, is a name: something, and not too long.
pub(crate) fn name(who: &str, what: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("{who}: its {what} can't be blank"));
    }
    if text.chars().count() > MAX_TEXT {
        return Err(format!("{who}: its {what} is over {MAX_TEXT} characters"));
    }
    Ok(())
}

impl AreaLine {
    pub(crate) fn check(&self, m: &Model, who: &str) -> Result<(), String> {
        if !m.area_sets.contains_key(&self.set) {
            return Err(format!("{who}: there's no area set `{}`", self.set));
        }
        self.curve.check(who)?;
        if let Some(p) = &self.picked {
            if m.wall(p.wall).is_none() {
                return Err(format!("{who}: {}, which it was taken from, isn't a wall", m.shown(p.wall)));
            }
            if !p.offset.is_finite() || p.offset.abs() > crate::model::MAX_COORD {
                return Err(format!("{who}: its offset from its wall is not finite or out of range"));
            }
        }
        Ok(())
    }
}

impl Area {
    pub(crate) fn check(&self, m: &Model, who: &str) -> Result<(), String> {
        name(who, "name", &self.name)?;
        if self.comments.chars().count() > MAX_TEXT {
            return Err(format!("{who}: its comments are over {MAX_TEXT} characters"));
        }
        if !m.area_types.contains_key(&self.type_name) {
            return Err(format!("{who}: there's no area type `{}`", self.type_name));
        }
        Ok(())
    }
}

// ---------- the loops ----------

/// One level's lines and areas of one set.
struct Loops {
    faces: geom::Faces,
    /// Where each area is, in order of id.
    placed: Vec<(Id, P2)>,
}

impl Loops {
    /// `set`'s on `level`, as they would be without the elements `gone`.
    fn find(m: &Model, level: Guid, set: &str, gone: &BTreeSet<Id>) -> Loops {
        let segs: Vec<(P2, P2)> = lines(m, level, set).filter(|(id, _)| !gone.contains(id)).flat_map(|(_, l)| segments(&l.curve)).collect();
        let placed = m
            .lookup()
            .rare("area")
            .filter(|id| !gone.contains(id))
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::Area(a)) if a.level == level && a.set(m) == Some(set) => Some((id, a.point)),
                _ => None,
            })
            .collect();
        Loops { faces: geom::Faces::new(geom::faces(&segs, TOL)), placed }
    }

    /// The loop round `p` and the area it is of: the first placed in it, if any was.
    fn first_at(&self, p: P2) -> Option<(Region, Option<Id>)> {
        let region = self.faces.region_in(p, TOL)?;
        let first = self.placed.iter().find(|(_, q)| crate::model::region_holds(&region, *q)).map(|(id, _)| *id);
        Some((region, first))
    }
}

/// The areas of a model for one look at it: each level's loops found once for each set.
pub struct Areas<'a> {
    m: &'a Model,
    loops: RefCell<BTreeMap<(Guid, String), Rc<Loops>>>,
    spellings: OnceCell<BTreeMap<(String, String), String>>,
}

impl<'a> Areas<'a> {
    pub fn new(m: &'a Model) -> Self {
        Areas { m, loops: RefCell::new(BTreeMap::new()), spellings: OnceCell::new() }
    }

    fn loops(&self, level: Guid, set: &str) -> Rc<Loops> {
        let key = (level, set.to_string());
        if let Some(l) = self.loops.borrow().get(&key) {
            return Rc::clone(l);
        }
        let made = Rc::new(Loops::find(self.m, level, set, &BTreeSet::new()));
        self.loops.borrow_mut().insert(key, Rc::clone(&made));
        made
    }

    /// What area `id` covers, or why it covers nothing: no loop of its set's lines closes round its point, or an area placed
    /// before it is in the same loop.
    pub fn bound(&self, id: Id, a: &Area) -> Result<Region, Unbound> {
        let Some(set) = a.set(self.m) else { return Err(Unbound::NotEnclosed) };
        let loops = self.loops(a.level, set);
        let region = loops.faces.region_in(a.point, TOL).ok_or(Unbound::NotEnclosed)?;
        let first = loops.placed.iter().take_while(|(o, _)| *o < id).find(|(_, p)| crate::model::region_holds(&region, *p));
        match first {
            Some((other, _)) => Err(Unbound::Shared(*other)),
            None => Ok(Region { outer: without_spurs(region.outer), holes: region.holes.into_iter().map(without_spurs).collect() }),
        }
    }

    /// Area `a`'s name as its set first spelled it: a name written `Deck` and `DECK` is one name, and totals as one.
    pub fn spelled<'n>(&'n self, a: &'n Area) -> &'n str {
        let spellings = self.spellings.get_or_init(|| {
            let mut out: BTreeMap<(String, String), String> = BTreeMap::new();
            for id in self.m.lookup().rare("area") {
                if let Some(Element::Area(a)) = self.m.elements.get(id) {
                    out.entry(spelling_key(self.m, a)).or_insert_with(|| a.name.trim().to_string());
                }
            }
            out
        });
        spellings.get(&spelling_key(self.m, a)).map_or(a.name.as_str(), String::as_str)
    }
}

fn spelling_key(m: &Model, a: &Area) -> (String, String) {
    (a.set(m).unwrap_or_default().to_string(), a.name.trim().to_lowercase())
}

/// The area lines of `set` on `level`, in order of id.
pub fn lines<'a>(m: &'a Model, level: Guid, set: &str) -> impl Iterator<Item = (Id, &'a AreaLine)> {
    let ids: Vec<Id> = m.lookup().rare("arealine").collect();
    let set = set.to_string();
    ids.into_iter().filter_map(move |id| match m.elements.get(id) {
        Some(Element::AreaLine(l)) if l.level == level && l.set == set => Some((id, l)),
        _ => None,
    })
}

/// A curve's pieces, straight ones.
pub(crate) fn segments(c: &Curve) -> Vec<(P2, P2)> {
    let points = c.points();
    points.windows(2).filter_map(|w| Some((*w.first()?, *w.last()?))).collect()
}

/// `ring` without the lines that run into it and back (a line drawn past its corner), which bound nothing.
fn without_spurs(ring: Vec<P2>) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::with_capacity(ring.len());
    for p in ring {
        // Back to the point before the last: the last was a spur's tip.
        if out.len() >= 2 && out.get(out.len() - 2).is_some_and(|q| *q == p) {
            out.pop();
        } else {
            out.push(p);
        }
    }
    // The same across the ring's start.
    loop {
        let n = out.len();
        if n < 4 {
            return out;
        }
        if out.get(n - 2) == out.first() {
            out.truncate(n - 2);
        } else if out.last() == out.get(1) {
            out.remove(0);
            out.pop();
            if out.is_empty() {
                return out;
            }
        } else {
            return out;
        }
    }
}

// ---------- rounding: the one place it is done ----------

/// How many places after the point the project shows an area's number to: as Project Units says for areas, else whole square
/// feet (and any other small unit), and hundredths of a square metre.
pub fn places(m: &Model) -> u8 {
    let said = m.display.options(crate::units::Quantity::Area).decimals;
    said.unwrap_or(if m.area(0.0).1 == "m²" { 2 } else { 0 })
}

/// `mm2` rounded to what the project shows of an area, still in mm².
pub fn rounded(m: &Model, mm2: f64) -> f64 {
    let per = m.area(1.0).0;
    if !(per.is_finite() && per > 0.0 && mm2.is_finite()) {
        return mm2;
    }
    let step = 10f64.powi(i32::from(places(m)));
    let shown = (mm2 * per * step).round() / step;
    m.display.options(crate::units::Quantity::Area).round_value(shown) / per
}

/// The total of `parts`, what each area covers in mm²: each is rounded as its label reads, and the rounded numbers are added.
pub fn total(m: &Model, parts: impl IntoIterator<Item = f64>) -> f64 {
    parts.into_iter().map(|x| rounded(m, x)).sum()
}

/// The word an area's unit is written as: the project's own symbol for areas, else SF for square feet, else the unit's.
pub fn unit(m: &Model) -> String {
    let own = m.display.options(crate::units::Quantity::Area).symbol.as_deref().filter(|s| !s.trim().is_empty());
    let unit = m.area(0.0).1;
    own.unwrap_or(if unit == "ft²" { "SF" } else { unit }).to_string()
}

/// An area as a plan's label writes it, rounded: `2,471 SF`, `229.56 m²`.
pub fn shown(m: &Model, mm2: f64) -> String {
    let options = m.display.options(crate::units::Quantity::Area);
    let value = m.area(rounded(m, mm2)).0;
    let number = m.display.decimal_style.apply(format!("{value:.*}", usize::from(places(m))), true);
    options.with_unit(number, &unit(m))
}

/// What a number that would count an area with no closed loop round it says instead: short of that area, it would still look
/// like the building's.
pub(crate) fn open_word(m: &Model) -> String {
    m.language.word(msg!("NOT ENCLOSED")).to_string()
}

// ---------- lines from walls ----------

/// A line taken from a wall's face, or one that joins two such lines.
#[derive(Clone, Debug)]
pub(crate) struct Taken {
    pub curve: Curve,
    pub picked: Option<Picked>,
}

/// How far to the left of wall `w`'s location line the line `offset` mm out from `face` is. A core face of a wall with no
/// structural layer is its finish face.
fn line_off(m: &Model, w: &crate::model::Wall, face: Face, offset: f64) -> f64 {
    let base = walls::face_offset(m, w, face).or_else(|| walls::face_offset(m, w, face.with_core(false))).unwrap_or(0.0);
    base + face.away(offset)
}

/// Whether taking `face` of wall `w` falls back to its finish face, for want of a structural layer.
pub(crate) fn no_studs(m: &Model, w: &crate::model::Wall, face: Face) -> bool {
    face.is_core() && walls::core_faces(m, w).is_none()
}

/// A stretch of the building's outline along one wall: `left`, whether the wall's left side (its own exterior) faces out.
#[derive(Debug, PartialEq)]
pub(crate) struct Run {
    wall: Id,
    left: bool,
    from: P2,
    to: P2,
}

/// The outlines of what the walls that `level`'s plan cuts enclose, each clockwise, in stretches along its walls: what faces
/// out is found from the walls' plan, whichever way round each was drawn. A wall that stands off the outline, or runs out from
/// it and ends, is no part of it.
/// Kept with the model until its elements or types change: a wall that moves asks it of each face its lines may be on.
fn outlines(m: &Model, level: Guid) -> Arc<Vec<Vec<Run>>> {
    // The plan's cut is said too: a view template may give it, which is no element.
    let cut = m.shown_range(level).cut.to_bits();
    let make = || {
        let f = footprint(m, level);
        f.rings.iter().filter_map(|ring| runs(m, &f.segs, &f.of, ring)).collect()
    };
    let kept = m.derived.outlines(&m.elements, &m.types, (level, cut), make);
    // Its twin, which tests hold it to.
    #[cfg(test)]
    assert_eq!(*kept, make(), "the outlines kept aren't those the walls make now");
    kept
}

/// The centre lines of the walls a level's plan cuts, the wall each is of, and the closed rings round the outside of them.
struct Footprint {
    segs: Vec<(P2, P2)>,
    of: Vec<Id>,
    rings: Vec<Vec<P2>>,
}

fn footprint(m: &Model, level: Guid) -> Footprint {
    let z = m.shown_range(level).cut;
    let keep = |w: &crate::model::Wall| m.spans(w, z) && w.panel_of.is_none();
    let index = m.wall_index();
    let mut segs: Vec<(P2, P2)> = Vec::new();
    let mut of: Vec<Id> = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Wall(w) = e else { continue };
        if !keep(w) {
            continue;
        }
        let line = walls::centre_line_filtered(m, *id, Some(&index), &keep);
        for pair in line.windows(2) {
            if let [a, b] = pair {
                segs.push((*a, *b));
                of.push(*id);
            }
        }
    }
    let around: Vec<Vec<P2>> = geom::faces(&segs, TOL).into_iter().filter(|f| geom::area(f) < 0.0).collect();
    let inside = |f: &Vec<P2>| {
        around.iter().any(|o| !std::ptr::eq(o, f) && geom::area(o) < geom::area(f) && f.iter().all(|p| geom::contains(o, *p)))
    };
    let rings = around.iter().filter(|f| !inside(f)).flat_map(|f| closed(f)).collect();
    Footprint { segs, of, rings }
}

/// The closed rings of outline `f` once the edges it walks both ways are out of it: a wall that runs out and ends, or one
/// that joins two blocks.
fn closed(f: &[P2]) -> Vec<Vec<P2>> {
    let key = |p: P2| (p.0.to_bits(), p.1.to_bits());
    let edges: Vec<(P2, P2)> = geom::ring_edges(f).collect();
    let walked: BTreeSet<_> = edges.iter().map(|(a, b)| (key(*a), key(*b))).collect();
    let mut left: Vec<(P2, P2)> = edges.into_iter().filter(|(a, b)| !walked.contains(&(key(*b), key(*a)))).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let (first, mut at) = left.remove(0);
        let mut ring = vec![first];
        while at != first {
            let Some(k) = left.iter().position(|(a, _)| *a == at) else { break };
            ring.push(at);
            at = left.remove(k).1;
        }
        if at == first && ring.len() >= 3 && geom::area(&ring).abs() > TOL * TOL {
            out.push(ring);
        }
    }
    out
}

/// The stretches of `ring` along the walls whose centre lines (`segs`, each of the wall `of` gives) it follows. None where an
/// edge is on no wall.
fn runs(m: &Model, segs: &[(P2, P2)], of: &[Id], ring: &[P2]) -> Option<Vec<Run>> {
    let near = |p: P2, (a, b): (P2, P2)| geom::dist_to_segment(p, a, b) <= 2.0 * TOL;
    let mut out: Vec<Run> = Vec::new();
    for (a, b) in geom::ring_edges(ring) {
        // Of two walls along one line, the one that reaches farther out.
        let wall = segs
            .iter()
            .zip(of)
            .filter(|(s, _)| near(a, **s) && near(b, **s))
            .filter_map(|(_, id)| {
                let w = m.wall(*id)?;
                let axis = Axis::of(w);
                let along = axis.tangent(axis.project((a + b) * 0.5).0);
                let left = along.dot(b - a) > 0.0;
                let (ext, int) = walls::faces(m, w);
                Some((*id, left, if left { ext } else { -int }))
            })
            .max_by(|x, y| x.2.total_cmp(&y.2).then(y.0.cmp(&x.0)))?;
        match out.last_mut() {
            Some(r) if r.wall == wall.0 && r.left == wall.1 => r.to = b,
            _ => out.push(Run { wall: wall.0, left: wall.1, from: a, to: b }),
        }
    }
    // The ring may start half way along a wall.
    if out.len() > 1
        && let (Some(first), Some(last)) = (out.first(), out.last())
        && first.wall == last.wall
        && first.left == last.left
    {
        let from = last.from;
        out.pop();
        if let Some(first) = out.first_mut() {
            first.from = from;
        }
    }
    Some(out)
}

/// The walls on the outline of what `level`'s plan cuts, and whether each one's left side faces out. A wall with a room on one
/// side of part of it and the outside on the other of another part has the side its longer part has.
pub(crate) fn facing(m: &Model, level: Guid) -> BTreeMap<Id, bool> {
    let mut longest: BTreeMap<Id, (f64, bool)> = BTreeMap::new();
    for r in outlines(m, level).iter().flatten() {
        let length = r.from.dist(r.to);
        let e = longest.entry(r.wall).or_insert((length, r.left));
        if length > e.0 {
            *e = (length, r.left);
        }
    }
    longest.into_iter().map(|(id, (_, left))| (id, left)).collect()
}

/// A line without ends that a wall's face lies on, straight or round.
enum Endless {
    Straight(P2, P2),
    Round(P2, f64),
}

impl Endless {
    fn of(axis: &Axis, off: f64) -> Endless {
        match (axis.centre(), axis.radius()) {
            (Some(c), Some(_)) => Endless::Round(c, axis.at(0.0, off).dist(c)),
            _ => Endless::Straight(axis.at(0.0, off), axis.at(axis.length(), off)),
        }
    }

    /// Where it crosses `other`, the crossing nearest `p`.
    fn crossing(&self, other: &Endless, p: P2) -> Option<P2> {
        let nearest = |points: Vec<P2>| points.into_iter().filter(|q| q.is_finite()).min_by(|a, b| a.dist(p).total_cmp(&b.dist(p)));
        match (self, other) {
            (Endless::Straight(a, b), Endless::Straight(c, d)) => {
                // Walls that all but run on from each other have no corner worth looking for.
                if (*b - *a).unit().cross((*d - *c).unit()).abs() < 0.02 {
                    return None;
                }
                geom::line_intersection(*a, *b, *c, *d)
            }
            (Endless::Straight(a, b), Endless::Round(c, r)) | (Endless::Round(c, r), Endless::Straight(a, b)) => {
                let u = (*b - *a).unit();
                let foot = *a + u * (*c - *a).dot(u);
                let half = (r * r - foot.dist(*c).powi(2)).max(0.0).sqrt();
                (foot.dist(*c) <= *r).then(|| nearest(vec![foot + u * half, foot - u * half])).flatten()
            }
            (Endless::Round(c, r), Endless::Round(d, s)) => {
                let gap = c.dist(*d);
                if gap <= TOL || gap > r + s || gap < (r - s).abs() {
                    return None;
                }
                let along = (r * r - s * s + gap * gap) / (2.0 * gap);
                let half = (r * r - along * along).max(0.0).sqrt();
                let u = (*d - *c).unit();
                let foot = *c + u * along;
                nearest(vec![foot + u.perp() * half, foot - u.perp() * half])
            }
        }
    }
}

/// Lines round the outside of what the walls `level`'s plan cuts enclose, on each wall's `face` as it faces out (`exterior`
/// the outside), `offset` mm out from it: closed, corner to corner, with a short line across where one wall's face stands out
/// past the next one's. An error where the walls close no loop.
pub(crate) fn exterior(m: &Model, level: Guid, face: Face, offset: f64) -> Result<Vec<Taken>, String> {
    let mut out = Vec::new();
    for ring in outlines(m, level).iter() {
        let sides: Vec<(&Run, Axis, f64, Face, f64)> = ring
            .iter()
            .filter_map(|r| {
                let w = m.wall(r.wall)?;
                let face = if r.left { face } else { face.flipped() };
                Some((r, Axis::of(w), line_off(m, w, face, offset), face, m.thickness(w).abs()))
            })
            .collect();
        let n = sides.len();
        // Each corner: where the line before it ends and the line after it starts.
        let corner = |k: usize| -> Option<(P2, P2)> {
            let (before, after) = (sides.get((k + n - 1) % n)?, sides.get(k)?);
            let p = after.0.from;
            let reach = 4.0 * (before.4 + after.4) + 2.0 * offset.abs() + TOL;
            let crossing = Endless::of(&before.1, before.2).crossing(&Endless::of(&after.1, after.2), p);
            if let Some(x) = crossing.filter(|x| x.dist(p) <= reach) {
                let x = geom::micron(x);
                return Some((x, x));
            }
            let on = |s: &(&Run, Axis, f64, Face, f64)| geom::micron(s.1.at(s.1.project(p).0, s.2));
            let (a, b) = (on(before), on(after));
            Some(if a.dist(b) <= TOL { (a, a) } else { (a, b) })
        };
        let corners: Vec<(P2, P2)> = (0..n).filter_map(corner).collect();
        if corners.len() != n {
            continue;
        }
        for (k, (run, axis, off, face, _)) in sides.iter().enumerate() {
            let (Some(&(end, start)), Some(&(to, _))) = (corners.get(k), corners.get((k + 1) % n)) else { continue };
            if end != start {
                out.push(Taken { curve: Curve::line(end, start), picked: None });
            }
            if start.dist(to) <= TOL {
                continue;
            }
            let curve = match axis.centre() {
                Some(_) => Curve::arc_through(start, to, axis.at((axis.project(start).0 + axis.project(to).0) / 2.0, *off)),
                None => Curve::line(start, to),
            };
            out.push(Taken { curve, picked: Some(Picked { wall: m.guid(run.wall), face: *face, offset }) });
        }
    }
    if out.is_empty() {
        return Err(
            "the walls this level's plan cuts don't close a loop, so there is no outside to follow: name the walls, or draw the lines \
                    with `points`"
                .into(),
        );
    }
    Ok(out)
}

/// The line on wall `id`'s `face`, `offset` mm out from it.
pub(crate) fn from_wall(m: &Model, id: Id, face: Face, offset: f64) -> Option<Taken> {
    let curve = walls::face_line(m, id, face, offset)?.map(geom::micron);
    Some(Taken { curve, picked: Some(Picked { wall: m.guid(id), face, offset }) })
}

/// Whether `a` and `b` are the same line, either way round.
pub(crate) fn same_line(a: &Curve, b: &Curve) -> bool {
    let ends = |p: P2, q: P2| a.start().dist(p) <= TOL && a.end().dist(q) <= TOL;
    let middle = |c: &Curve| {
        let points = c.points();
        points.get(points.len() / 2).copied()
    };
    (ends(b.start(), b.end()) || ends(b.end(), b.start()))
        && a.points().len() == b.points().len()
        && match (middle(a), middle(b)) {
            // Of a straight line, one of its ends; of an arc or a path, a point of it.
            (Some(p), Some(_)) => segments(b).iter().any(|(c, d)| geom::dist_to_segment(p, *c, *d) <= TOL),
            _ => false,
        }
}

/// Whether area line `l` is on the face it was taken from, or none where it is no wall's.
pub(crate) fn on_wall(m: &Model, l: &AreaLine) -> Option<bool> {
    let p = l.picked?;
    let Some(w) = m.wall(p.wall) else { return Some(false) };
    let (axis, off) = (Axis::of(w), line_off(m, w, p.face, p.offset));
    Some([l.curve.start(), l.curve.middle(), l.curve.end()].into_iter().all(|q| (axis.project(q).1 - off).abs() <= TOL))
}

/// Area line `l` with `curve` in place of its own, after an edit of the line: still its wall's while it runs along the wall, as
/// far out from the face as it now is.
pub(crate) fn redrawn(m: &Model, l: &AreaLine, curve: Curve) -> AreaLine {
    let picked = l.picked.filter(|_| on_wall(m, l) == Some(true)).and_then(|p| {
        let axis = Axis::of(m.wall(p.wall)?);
        let off = axis.project(curve.middle()).1;
        let by = p.face.away(off - line_off(m, m.wall(p.wall)?, p.face, p.offset));
        let p = if by.abs() <= TOL { p } else { Picked { offset: p.offset + by, ..p } };
        (on_wall(m, &AreaLine { picked: Some(p), curve: curve.clone(), ..l.clone() }) == Some(true)).then_some(p)
    });
    AreaLine { curve, picked, ..l.clone() }
}

/// Area line `l` on the other face of its wall, over the same stretch of it; whole where it was its face's whole line. An error
/// for a line of no wall, and for one on its wall's centre, which has no other side.
pub(crate) fn flipped(m: &Model, id: Id, l: &AreaLine) -> Result<Taken, String> {
    let none = || format!("area line {id} was drawn, not taken from a wall, so it has no other face to go to");
    let p = l.picked.ok_or_else(none)?;
    if p.face == Face::Centre && p.offset == 0.0 {
        return Err(format!("area line {id} is on its wall's centre line, which has no other side"));
    }
    // A line off the centre goes as far off it on the other side.
    let to = if p.face == Face::Centre { Picked { offset: -p.offset, ..p } } else { Picked { face: p.face.flipped(), ..p } };
    let (w, wall) = (m.wall(p.wall).ok_or_else(none)?, m.elements.id(p.wall).ok_or_else(none)?);
    let whole = |p: Picked| from_wall(m, wall, p.face, p.offset).map(|t| t.curve);
    if whole(p).is_some_and(|c| same_line(&c, &l.curve))
        && let Some(curve) = whole(to)
    {
        return Ok(Taken { curve, picked: Some(to) });
    }
    let (axis, off) = (Axis::of(w), line_off(m, w, to.face, to.offset));
    let across = |q: P2| axis.at(axis.project(q).0, off);
    let (a, b) = (geom::micron(across(l.curve.start())), geom::micron(across(l.curve.end())));
    let curve = if axis.centre().is_some() { Curve::arc_through(a, b, across(l.curve.middle())) } else { Curve::line(a, b) };
    Ok(Taken { curve, picked: Some(to) })
}

/// The lines of `set` (on `level`, or on every one) that are off the walls they were taken from.
pub fn off_wall_ids(m: &Model, level: Option<Guid>, set: &str) -> Vec<Id> {
    let off = |id: &Id| {
        matches!(m.elements.get(*id), Some(Element::AreaLine(l))
            if l.set == set && level.is_none_or(|x| l.level == x) && on_wall(m, l) == Some(false))
    };
    m.lookup().rare("arealine").filter(off).collect()
}

/// What to say of the lines of `set` (on `level`, or on every one) that are off the walls they were taken from: their areas
/// are what they were before the walls moved. None where there are none.
pub(crate) fn off_walls(m: &Model, level: Option<Guid>, set: &str) -> Option<String> {
    off_text(&off_wall_ids(m, level, set), set)
}

fn off_text(ids: &[Id], set: &str) -> Option<String> {
    let shown = ids.iter().take(10).map(Id::to_string).collect::<Vec<_>>().join(", ");
    let more = if ids.len() > 10 { ", …" } else { "" };
    (!ids.is_empty()).then(|| {
        format!(
            "{} area line(s) of `{set}` are off the walls they were taken from, so their areas are out of date ({shown}{more}): \
             take those walls again with `area_line`",
            ids.len()
        )
    })
}

/// The areas of `set`, on every level, whose number is what it was before a wall moved: a line round them is off the wall it was
/// taken from.
pub fn out_of_date(m: &Model, set: &str) -> Vec<Id> {
    let level = |id: Id| if let Some(Element::AreaLine(l)) = m.elements.get(id) { Some(l.level) } else { None };
    let levels: BTreeSet<Guid> = off_wall_ids(m, None, set).into_iter().filter_map(level).collect();
    let mut out: Vec<Id> = levels.into_iter().flat_map(|level| Look::new(m, level, set).out_of_date()).collect();
    out.sort_unstable();
    out
}

/// A command's reply `v` with a warning of the area lines it left off the walls they were taken from, and none of those that
/// were off them `before` it.
pub(crate) fn warn_of_left(mut v: serde_json::Value, m: &Model, before: &Model) -> serde_json::Value {
    if !walls_changed(m, before) && !lines_changed(m, before) {
        return v;
    }
    let Some(o) = v.as_object_mut() else { return v };
    let was_off = |id: &Id| matches!(before.elements.get(*id), Some(Element::AreaLine(l)) if on_wall(before, l) == Some(false));
    for set in m.area_sets.keys() {
        let mut ids = off_wall_ids(m, None, set);
        ids.retain(|id| !was_off(id));
        let Some(text) = off_text(&ids, set) else { continue };
        if let Some(list) = o.entry("warnings").or_insert_with(|| serde_json::json!([])).as_array_mut()
            && !list.iter().any(|w| w.as_str() == Some(text.as_str()))
        {
            list.push(text.into());
        }
    }
    v
}

/// The stretch of its wall each line is on, from its one end to its other.
pub(crate) type Spans = BTreeMap<Id, (f64, f64)>;

/// What taking lines from walls does to the lines there already.
#[derive(Default)]
pub(crate) struct Retaken {
    /// The lines there is none of yet.
    pub new: Vec<Taken>,
    /// Those there already, each with the curve and the wall it has now.
    pub kept: Vec<(Id, Curve, Option<Picked>)>,
    /// Those another takes the place of, and the joints their moving left behind.
    pub gone: Vec<Id>,
    /// How many of the lines given were there already, where they are.
    pub there: usize,
}

/// A stretch of a wall's face being taken: how far along the wall it starts and ends, where, its curve while it is the one
/// given, and the lines there it stands for.
struct Stretch {
    lo: (f64, P2),
    hi: (f64, P2),
    curve: Option<Curve>,
    was: Vec<Id>,
}

/// `made`, lines taken from walls or drawn, against those of `set` on `level`: a wall has one line on a stretch of a face, so
/// one that is there is brought to where the wall is now. `exterior`, that `made` is the building's outline: a line that goes
/// on along its wall past the outline, between two areas inside, still does. `spans`, how far along its wall each line there is of
/// a wall that has just moved, which where the line lies no longer tells.
pub(crate) fn retake(m: &Model, level: Guid, set: &str, made: Vec<Taken>, exterior: bool, spans: &Spans) -> Retaken {
    let before: Vec<(Id, &AreaLine)> = lines(m, level, set).collect();
    let same_face = |a: &Picked, b: &Picked| a.wall == b.wall && a.face == b.face && (a.offset - b.offset).abs() <= 1e-6;
    let mut out = Retaken::default();
    // Those already dealt with, with what became of each.
    let mut done: BTreeSet<Id> = BTreeSet::new();
    let mut faces: Vec<(Picked, Vec<Curve>)> = Vec::new();
    let mut loose: Vec<Taken> = Vec::new();
    for t in made {
        let Some(p) = t.picked else {
            loose.push(t);
            continue;
        };
        match faces.iter_mut().find(|(q, _)| same_face(q, &p)) {
            Some((_, curves)) => curves.push(t.curve),
            None => faces.push((p, vec![t.curve])),
        }
    }
    let mut old_ends: Vec<P2> = Vec::new();
    for (p, curves) in faces {
        let had: Vec<&(Id, &AreaLine)> = before.iter().filter(|(_, l)| l.picked.is_some_and(|q| same_face(&q, &p))).collect();
        let Some(w) = m.wall(p.wall).filter(|_| !had.is_empty()) else {
            loose.extend(curves.into_iter().map(|curve| Taken { curve, picked: Some(p) }));
            continue;
        };
        let (axis, off) = (Axis::of(w), line_off(m, w, p.face, p.offset));
        let straight = axis.centre().is_none();
        // How far along the wall a point is; past its ends too, along a straight one.
        let along = |q: P2| if straight { (q - w.start).dot((w.end - w.start).unit()) } else { axis.project(q).0 };
        let span = |c: &Curve| {
            let (a, b) = ((along(c.start()), c.start()), (along(c.end()), c.end()));
            if a.0 <= b.0 { (a, b) } else { (b, a) }
        };
        let whole = m.elements.id(p.wall).and_then(|id| walls::face_line(m, id, p.face, p.offset)).map(|c| span(&c));
        let (first, last) = whole.map_or((0.0, axis.length()), |(a, b)| (a.0, b.0));
        // What is less than this past the outline's corner is the wall's own thickness there.
        let reach = 2.0 * m.thickness(w).abs() + TOL;
        let place = |s: f64| (s, geom::micron(axis.at(s, off)));
        let mut stretches: Vec<Stretch> = curves
            .into_iter()
            .map(|c| {
                let (lo, hi) = span(&c);
                Stretch { lo, hi, curve: Some(c), was: Vec::new() }
            })
            .collect();
        for (id, l) in had {
            let known = spans.get(id).map(|&(a, b)| if a <= b { (a, b) } else { (b, a) });
            let on = known.is_none() && on_wall(m, l) == Some(true);
            let (a, b) = known.map_or_else(|| span(&l.curve), |(a, b)| (place(a), place(b)));
            let (from, to) = (a.0.clamp(first, last.max(first)), b.0.clamp(first, last.max(first)));
            let touched: Vec<usize> =
                (0..stretches.len()).filter(|k| stretches.get(*k).is_some_and(|s| to.min(s.hi.0) - from.max(s.lo.0) > TOL)).collect();
            let Some((&at, rest)) = touched.split_first() else {
                // Of another part of the wall: it only goes where the wall went.
                if !on && to - from > TOL {
                    stretches.push(Stretch { lo: place(from), hi: place(to), curve: None, was: vec![*id] });
                }
                continue;
            };
            // It runs over all of them, so they are one.
            for k in rest.iter().rev() {
                let other = stretches.remove(*k);
                let Some(s) = stretches.get_mut(at) else { continue };
                if other.lo.0 < s.lo.0 {
                    s.lo = other.lo;
                }
                if other.hi.0 > s.hi.0 {
                    s.hi = other.hi;
                }
                s.curve = None;
                s.was.extend(other.was);
            }
            let Some(s) = stretches.get_mut(at) else { continue };
            s.was.push(*id);
            if exterior {
                if s.lo.0 - from > reach {
                    (s.lo, s.curve) = (place(from), None);
                }
                if to - s.hi.0 > reach {
                    (s.hi, s.curve) = (place(to), None);
                }
            } else if on {
                // Run on to the line it meets, as it was left.
                if a.0 < s.lo.0 && s.lo.0 - a.0 <= reach {
                    (s.lo, s.curve) = (a, None);
                }
                if b.0 > s.hi.0 && b.0 - s.hi.0 <= reach {
                    (s.hi, s.curve) = (b, None);
                }
            }
        }
        for s in stretches {
            let curve = match s.curve {
                Some(c) => c,
                None if straight => Curve::line(s.lo.1, s.hi.1),
                None => Curve::arc_through(s.lo.1, s.hi.1, axis.at((s.lo.0 + s.hi.0) / 2.0, off)),
            };
            let Some((&id, others)) = s.was.split_first() else {
                loose.push(Taken { curve, picked: Some(p) });
                continue;
            };
            done.extend(&s.was);
            out.gone.extend(others);
            let was = before.iter().find(|(x, _)| *x == id).map(|(_, l)| &l.curve);
            if let Some(was) = was.filter(|c| same_line(c, &curve)) {
                out.there += 1;
                out.kept.push((id, was.clone(), Some(p)));
            } else {
                old_ends.extend(was.into_iter().flat_map(|c| [c.start(), c.end()]));
                out.kept.push((id, curve, Some(p)));
            }
        }
    }
    // The lines no wall was taken again for, less the joints that closed a step where it no longer is.
    let mut left: Vec<&(Id, &AreaLine)> = before.iter().filter(|(id, _)| !done.contains(id)).collect();
    if !old_ends.is_empty() {
        let at = |ends: &[P2], q: P2| ends.iter().any(|e| e.dist(q) <= TOL);
        let ends: Vec<P2> = before.iter().filter(|(_, l)| l.picked.is_some()).flat_map(|(_, l)| [l.curve.start(), l.curve.end()]).collect();
        let segs: Vec<(P2, P2)> = out
            .kept
            .iter()
            .map(|(_, c, _)| c)
            .chain(loose.iter().map(|t| &t.curve))
            .chain(left.iter().filter(|(_, l)| l.picked.is_some()).map(|(_, l)| &l.curve))
            .flat_map(segments)
            .collect();
        let held = |q: P2| segs.iter().any(|(c, d)| geom::dist_to_segment(q, *c, *d) <= TOL);
        left.retain(|(id, l)| {
            let (a, b) = (l.curve.start(), l.curve.end());
            let joint = l.picked.is_none() && segments(&l.curve).len() == 1 && a.dist(b) <= MAX_STEP && at(&ends, a) && at(&ends, b);
            // One lying along a single line now closes no step.
            let along = || segs.iter().any(|(c, d)| [a, b].iter().all(|q| geom::dist_to_segment(*q, *c, *d) <= TOL));
            let stale = joint && (at(&old_ends, a) || at(&old_ends, b)) && (!(held(a) && held(b)) || along());
            if stale {
                out.gone.push(*id);
            }
            !stale
        });
    }
    // The rest: what is there already is not drawn again, and is its wall's where it was no other's.
    for t in loose {
        if let Some((id, l)) = left.iter().find(|(_, l)| same_line(&l.curve, &t.curve)) {
            out.there += 1;
            let free = l.picked.is_none_or(|q| t.picked.is_some_and(|p| p.wall == q.wall));
            if free && t.picked.is_some() && !out.kept.iter().any(|(k, ..)| k == id) {
                out.kept.push((*id, l.curve.clone(), t.picked));
            }
        } else if out.kept.iter().map(|(_, c, _)| c).chain(out.new.iter().map(|n| &n.curve)).any(|c| same_line(c, &t.curve)) {
            out.there += 1;
        } else {
            out.new.push(t);
        }
    }
    out
}

/// The straight lines of `set` on `level`, taken from walls, that ended on another where `before` says the lines that have moved
/// were, and now run past it: each cut back to it there, its other end as it was. Two that both moved are cut to their corner,
/// also where a joint, now one of `gone`, lay between them.
pub(crate) fn overshot(m: &Model, level: Guid, set: &str, before: &BTreeMap<Id, Curve>, gone: &[Curve]) -> Vec<(Id, Curve)> {
    struct Now {
        id: Id,
        segs: Vec<(P2, P2)>,
        was: Vec<(P2, P2)>,
        from_wall: bool,
    }
    let now = |(id, l): (Id, &AreaLine)| {
        let segs = segments(&l.curve);
        let was = before.get(&id).map_or_else(|| segs.clone(), segments);
        Now { id, segs, was, from_wall: l.picked.is_some() }
    };
    let all: Vec<Now> = lines(m, level, set).map(now).collect();
    let near = |q: P2, (c, d): (P2, P2)| geom::dist_to_segment(q, c, d) <= TOL;
    let mut out = Vec::new();
    for l in all.iter().filter(|l| l.from_wall && l.segs.len() == 1) {
        let Some(&(a, b)) = l.segs.first() else { continue };
        let others = || all.iter().filter(|o| o.id != l.id);
        // Where the line crosses one that end was on, nearest the end; the end itself when it is still on something.
        let cut = |q: P2| {
            if others().any(|o| o.segs.iter().any(|s| near(q, *s))) {
                return q;
            }
            let ends = l.was.first().map(|s| s.0).into_iter().chain(l.was.last().map(|s| s.1));
            let old = ends.min_by(|x, y| x.dist(q).total_cmp(&y.dist(q))).unwrap_or(q);
            let far = |c: &Curve| match (c.start(), c.end()) {
                (a, b) if a.dist(old) <= TOL => Some(b),
                (a, b) if b.dist(old) <= TOL => Some(a),
                _ => None,
            };
            let met: Vec<P2> = gone.iter().filter_map(far).chain([old]).collect();
            others()
                .filter(|o| o.was.iter().any(|s| met.iter().any(|q| near(*q, *s))))
                .flat_map(|o| o.segs.iter().copied())
                .filter_map(|(c, d)| Some((geom::line_intersection(a, b, c, d)?, c, d)))
                .filter(|&(x, c, d)| x.is_finite() && near(x, (a, b)) && near(x, (c, d)))
                .map(|(x, ..)| geom::micron(x))
                .min_by(|x, y| x.dist(q).total_cmp(&y.dist(q)))
                .unwrap_or(q)
        };
        let (from, to) = (cut(a), cut(b));
        if (from != a || to != b) && from.dist(to) > TOL {
            out.push((l.id, Curve::line(from, to)));
        }
    }
    out
}

/// The lines of `set` on `level`, taken from walls, that ended on a line that has moved from where `before` says it was, and now
/// end on nothing.
pub(crate) fn left_short(m: &Model, level: Guid, set: &str, before: &BTreeMap<Id, Curve>) -> Vec<Id> {
    if before.is_empty() {
        return Vec::new();
    }
    let was: Vec<(P2, P2)> = before.values().flat_map(segments).collect();
    let all: Vec<(Id, &AreaLine)> = lines(m, level, set).collect();
    let near = |q: P2, (c, d): (P2, P2)| geom::dist_to_segment(q, c, d) <= TOL;
    let left = |id: Id, q: P2| {
        was.iter().any(|s| near(q, *s)) && !all.iter().any(|(o, l)| *o != id && segments(&l.curve).into_iter().any(|s| near(q, s)))
    };
    all.iter()
        .filter(|(id, l)| l.picked.is_some() && !before.contains_key(id) && (left(*id, l.curve.start()) || left(*id, l.curve.end())))
        .map(|(id, _)| *id)
        .collect()
}

/// The straight lines of `set` on `level` drawn by hand that ended on a line that has moved from where `before` says it was, or past
/// it by no more than its wall is thick, and now end on nothing: each run on, or cut back, along itself to meet that line again,
/// where it does.
pub(crate) fn drawn_to(m: &Model, level: Guid, set: &str, before: &BTreeMap<Id, Curve>) -> Vec<(Id, Curve)> {
    struct Line {
        id: Id,
        segs: Vec<(P2, P2)>,
        was: Option<Vec<(P2, P2)>>,
        /// How thick the wall it was taken from is.
        thick: Option<f64>,
    }
    let near = |q: P2, (c, d): (P2, P2)| geom::dist_to_segment(q, c, d) <= TOL;
    let line = |(id, l): (Id, &AreaLine)| {
        let thick = l.picked.map(|p| m.wall(p.wall).map_or(0.0, |w| m.thickness(w).abs()));
        Line { id, segs: segments(&l.curve), was: before.get(&id).map(segments), thick }
    };
    let all: Vec<Line> = lines(m, level, set).map(line).collect();
    let to = |id: Id, q: P2, other: P2| {
        if all.iter().any(|o| o.id != id && o.segs.iter().any(|s| near(q, *s))) {
            return q;
        }
        let crossing = |&(c, d): &(P2, P2)| geom::line_intersection(q, other, c, d).filter(|x| x.is_finite() && near(*x, (c, d)));
        let ended = |l: &&Line| {
            let past = |s: &(P2, P2)| crossing(s).is_some_and(|x| near(x, (q, other)) && x.dist(q) <= l.thick.unwrap_or(0.0));
            l.was.iter().flatten().any(|s| near(q, *s) || past(s))
        };
        all.iter()
            .filter(ended)
            .flat_map(|l| l.segs.iter().filter_map(crossing))
            // Never past its other end, which would turn it round.
            .filter(|x| (*x - other).dot((q - other).unit()) > TOL)
            .map(geom::micron)
            .min_by(|x, y| x.dist(q).total_cmp(&y.dist(q)))
            .unwrap_or(q)
    };
    all.iter()
        .filter(|l| l.thick.is_none() && l.segs.len() == 1 && l.was.is_none())
        .filter_map(|l| {
            let &(a, b) = l.segs.first()?;
            let from = to(l.id, a, b);
            let end = to(l.id, b, from);
            ((from != a || end != b) && from.dist(end) > TOL).then(|| (l.id, Curve::line(from, end)))
        })
        .collect()
}

/// What makes the lines of a set that were taken from walls close their loops.
#[derive(Default)]
pub(crate) struct Met {
    /// The lines that run on to meet another, each with its new curve.
    pub moved: Vec<(Id, Curve)>,
    /// Short lines across the steps left between the faces of walls that carry on from each other.
    pub joints: Vec<Curve>,
}

/// The straight lines taken from walls, of `set` on `level`, that stop just short of another line there, run on to meet it: a
/// wall that butts into another ends at its face, not at its studs. One that comes level with another's end without touching it,
/// their walls' faces being out of line, is joined to it across the step. Only the lines in `new` look for a line to meet, and an
/// older one for a line in `new`: what stood open before stays as it was left.
pub(crate) fn met(m: &Model, level: Guid, set: &str, new: &BTreeSet<Id>) -> Met {
    if new.is_empty() {
        return Met::default();
    }
    let all: Vec<(Id, &AreaLine)> = lines(m, level, set).collect();
    let thickest = |l: &AreaLine| l.picked.and_then(|p| m.wall(p.wall)).map_or(0.0, |w| m.thickness(w).abs());
    // As far as a thick wall is across, twice over, and no farther than any wall is.
    let widest = all.iter().map(|(_, l)| thickest(l)).filter(|t| t.is_finite()).fold(0.0, f64::max);
    let reach = (2.0 * widest + TOL).min(MAX_STEP);
    // Each line, its stretches and whether it is one a wall gave, straight.
    type Now = (Id, Vec<(P2, P2)>, bool);
    let mut now: Vec<Now> = all
        .iter()
        .map(|(id, l)| {
            let segs = segments(&l.curve);
            let straight = l.picked.is_some() && segs.len() == 1;
            (*id, segs, straight)
        })
        .collect();
    let mut moved: BTreeSet<Id> = BTreeSet::new();
    let mut joints: Vec<(P2, P2)> = Vec::new();
    for i in 0..now.len() {
        for at_end in [false, true] {
            let Some((id, segs, true)) = now.get(i) else { continue };
            let (id, Some(&(a, b))) = (*id, segs.first()) else { continue };
            let (from, end) = if at_end { (a, b) } else { (b, a) };
            let way = (end - from).unit();
            let others = || now.iter().enumerate().filter(|(j, _)| *j != i).flat_map(|(_, (_, s, _))| s.iter().copied());
            if others().chain(joints.iter().copied()).any(|(c, d)| geom::dist_to_segment(end, c, d) <= TOL) {
                continue;
            }
            let fresh = new.contains(&id);
            // The nearest line it can run on to; failing that, the nearest whose end it comes level with.
            let meets = now
                .iter()
                .enumerate()
                .filter(|(j, (o, ..))| *j != i && (fresh || new.contains(o)))
                .flat_map(|(_, (_, s, _))| s.iter().copied());
            let hit = meets
                .filter(|(c, d)| way.cross((*d - *c).unit()).abs() > 0.02)
                .filter_map(|(c, d)| Some((geom::line_intersection(a, b, c, d)?, c, d)))
                .filter(|(x, c, d)| {
                    let on = (*x - end).dot(way);
                    x.is_finite() && on >= -TOL && on <= reach && geom::dist_to_segment(*x, *c, *d) <= reach
                })
                .map(|(x, c, d)| {
                    let step = (geom::dist_to_segment(x, c, d) > TOL).then(|| if x.dist(c) <= x.dist(d) { c } else { d });
                    (geom::micron(x), step)
                })
                .min_by(|(x, s), (y, t)| {
                    let far = |x: &P2, s: &Option<P2>| s.map_or(x.dist(end), |s| x.dist(end) + x.dist(s));
                    s.is_some().cmp(&t.is_some()).then(far(x, s).total_cmp(&far(y, t)))
                });
            let Some((x, step)) = hit else { continue };
            joints.extend(step.map(|s| (x, geom::micron(s))));
            if x.dist(end) > 0.0
                && let Some((_, segs, _)) = now.get_mut(i)
            {
                *segs = vec![if at_end { (a, x) } else { (x, b) }];
                moved.insert(id);
            }
        }
    }
    let moved = now
        .into_iter()
        .filter(|(id, ..)| moved.contains(id))
        .filter_map(|(id, segs, _)| segs.first().map(|(a, b)| (id, Curve::line(*a, *b))))
        .collect();
    Met { moved, joints: joints.into_iter().map(|(a, b)| Curve::line(a, b)).collect() }
}
