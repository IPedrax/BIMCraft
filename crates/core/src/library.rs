//! The project's library, as elements are, has ids and GUIDs: each type, material, picture, family, project parameter, view
//! filter, view template, phase, phase filter, design option set and design option. Its id comes from the same count as the
//! elements' (an id names one thing in the whole project); its GUID is made once and never changes, and survives renames.
//!
//! What uses one names it in memory, as the code always has (`type_name`, a layer's `material`, a view's `template`…), and
//! [`Library`] knows which name is which GUID. In a file, every such name is the GUID instead ([`Model::to_json`]), and an
//! element's values of project parameters are keyed by theirs: renaming changes nothing a file holds but the name. A name
//! that is a GUID is refused, so the two never mix.

use bimcraft_i18n::ui_msg;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};

use crate::ids::{Guid, Id};

/// Where the library's ids start, counting down.
pub const LAST_ID: Id = 999_999;
use crate::model::{Element, Layer, Model, Wall};
use serde_json::Value;

/// What a library entry is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A type, of a category: `wall`, `door`, `beam`…
    Type(String),
    Material,
    Picture,
    /// A scan point clouds place.
    Cloud,
    /// A CAD drawing imports place.
    Cad,
    Family,
    Parameter,
    ViewFilter,
    ViewTemplate,
    Phase,
    PhaseFilter,
    OptionSet,
    /// A design option, named `set: option`.
    DesignOption,
    /// A family's type, named `family: type`.
    FamilyType,
    /// A family's parameter, named `family: parameter`.
    FamilyParameter,
    LinePattern,
    LineStyle,
    FillPattern,
    FilledRegionType,
    DetailGroup,
    ModelGroup,
    TextType,
    /// A viewport type: how a viewport's title, rule and automatic scale show and are lettered.
    ViewportType,
    /// A named set of parameters for `reinforce`, for one kind of host.
    ReinforcementPreset,
    DimensionType,
    /// A spot coordinate type: how a spot coordinate draws and reads.
    SpotCoordinateType,
    /// A spot elevation type: how a spot elevation's label reads and draws.
    SpotElevationType,
    /// A level type: how a level's label reads and draws.
    LevelType,
    /// A tag type: what a tag says and how it is drawn.
    TagType,
    /// A section type: the marks, heading and numbering of sections.
    SectionType,
    /// An elevation type: the mark, heading and numbering of elevations.
    ElevationType,
    /// A grid type, which says how a grid draws and letters its name.
    GridType,
    /// A voltage the electrical settings define, with the band a device may read within.
    Voltage,
    /// A distribution system, which names the voltages it supplies.
    DistributionSystem,
    /// A wire type, with the ampacity of each section.
    WireType,
    /// An area set: one way to measure the building.
    AreaSet,
    /// An area type: the set, colour and total group of its areas.
    AreaType,
    /// A title block a sheet may be drawn with.
    TitleBlock,
    /// A technical standard of the project's own.
    Standard,
    /// A dictionary project parameters came from.
    Dictionary,
    /// A location: one position of the building in the shared coordinates.
    Location,
    /// The Project Base Point or the Survey Point.
    CoordinatePoint,
    /// A print set: views and sheets printed together.
    PrintSet,
    /// A publishing set: print sets in folders, each written as a format.
    PublishSet,
    RevisionNumbering,
    /// A revision system: one of the lists of revisions the project switches between.
    RevisionSystem,
    /// A project's plant database, and a plant of one, named `database: botanical name`.
    PlantDatabase,
    Plant,
    /// A classification table loaded into the project.
    Classification,
    /// A key table, and a column and a row of one, each named `table: name`.
    KeyTable,
    KeyColumn,
    KeyRow,
    /// A browser organization scheme: how the Project Browser groups views, sheets or schedules.
    BrowserScheme,
}

impl Kind {
    /// What it is called, as messages and listings say: `wall type`, `material`, `design option`.
    pub fn label(&self) -> String {
        match self {
            Kind::Type(c) => format!("{c} type"),
            Kind::Material => ui_msg!("material").into(),
            Kind::Picture => ui_msg!("picture").into(),
            Kind::Cloud => "scan".into(),
            Kind::Cad => ui_msg!("CAD drawing").into(),
            Kind::Family => ui_msg!("family").into(),
            Kind::Parameter => ui_msg!("parameter").into(),
            Kind::ViewFilter => "view filter".into(),
            Kind::ViewTemplate => "view template".into(),
            Kind::Phase => ui_msg!("phase").into(),
            Kind::PhaseFilter => ui_msg!("phase filter").into(),
            Kind::OptionSet => ui_msg!("design option set").into(),
            Kind::DesignOption => ui_msg!("design option").into(),
            Kind::FamilyType => "family type".into(),
            Kind::FamilyParameter => "family parameter".into(),
            Kind::LinePattern => "line pattern".into(),
            Kind::LineStyle => "line style".into(),
            Kind::FillPattern => "fill pattern".into(),
            Kind::FilledRegionType => "filled region type".into(),
            Kind::DetailGroup => "detail group".into(),
            Kind::ModelGroup => "model group".into(),
            Kind::TextType => "text type".into(),
            Kind::ViewportType => "viewport type".into(),
            Kind::ReinforcementPreset => "reinforcement preset".into(),
            Kind::DimensionType => "dimension type".into(),
            Kind::SpotCoordinateType => "spot coordinate type".into(),
            Kind::SpotElevationType => "spot elevation type".into(),
            Kind::LevelType => "level type".into(),
            Kind::TagType => "tag type".into(),
            Kind::SectionType => "section type".into(),
            Kind::ElevationType => "elevation type".into(),
            Kind::GridType => "grid type".into(),
            Kind::Voltage => "voltage".into(),
            Kind::DistributionSystem => "distribution system".into(),
            Kind::WireType => "wire type".into(),
            Kind::AreaSet => "area set".into(),
            Kind::AreaType => "area type".into(),
            Kind::TitleBlock => "title block".into(),
            Kind::Standard => "technical standard".into(),
            Kind::Dictionary => "parameter dictionary".into(),
            Kind::Location => ui_msg!("location").into(),
            Kind::CoordinatePoint => "coordinate point".into(),
            Kind::PrintSet => ui_msg!("print set").into(),
            Kind::PublishSet => ui_msg!("publishing set").into(),
            Kind::RevisionNumbering => ui_msg!("revision numbering").into(),
            Kind::RevisionSystem => ui_msg!("revision system").into(),
            Kind::PlantDatabase => "plant database".into(),
            Kind::Plant => "plant".into(),
            Kind::Classification => "classification table".into(),
            Kind::KeyTable => "key table".into(),
            Kind::KeyColumn => "key table column".into(),
            Kind::KeyRow => "key".into(),
            Kind::BrowserScheme => ui_msg!("browser organization").into(),
        }
    }

    fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "material" => Kind::Material,
            "picture" => Kind::Picture,
            "cloud" => Kind::Cloud,
            "cad" => Kind::Cad,
            "family" => Kind::Family,
            "parameter" => Kind::Parameter,
            "dictionary" => Kind::Dictionary,
            "classification" => Kind::Classification,
            "view-filter" => Kind::ViewFilter,
            "view-template" => Kind::ViewTemplate,
            "phase" => Kind::Phase,
            "phase-filter" => Kind::PhaseFilter,
            "option-set" => Kind::OptionSet,
            "design-option" => Kind::DesignOption,
            "family-type" => Kind::FamilyType,
            "family-parameter" => Kind::FamilyParameter,
            "line-pattern" => Kind::LinePattern,
            "line-style" => Kind::LineStyle,
            "fill-pattern" => Kind::FillPattern,
            "filled-region-type" => Kind::FilledRegionType,
            "detail-group" => Kind::DetailGroup,
            "model-group" => Kind::ModelGroup,
            "text-type" => Kind::TextType,
            "viewport-type" => Kind::ViewportType,
            "reinforcement-preset" => Kind::ReinforcementPreset,
            "dimension-type" => Kind::DimensionType,
            "spot-coordinate-type" => Kind::SpotCoordinateType,
            "spot-elevation-type" => Kind::SpotElevationType,
            "level-type" => Kind::LevelType,
            "tag-type" => Kind::TagType,
            "section-type" => Kind::SectionType,
            "elevation-type" => Kind::ElevationType,
            "grid-type" => Kind::GridType,
            "voltage" => Kind::Voltage,
            "distribution-system" => Kind::DistributionSystem,
            "wire-type" => Kind::WireType,
            "area-set" => Kind::AreaSet,
            "area-type" => Kind::AreaType,
            "title-block" => Kind::TitleBlock,
            "standard" => Kind::Standard,
            "location" => Kind::Location,
            "coordinate-point" => Kind::CoordinatePoint,
            "print-set" => Kind::PrintSet,
            "publish-set" => Kind::PublishSet,
            "revision-numbering" => Kind::RevisionNumbering,
            "revision-system" => Kind::RevisionSystem,
            "browser-scheme" => Kind::BrowserScheme,
            "plant-database" => Kind::PlantDatabase,
            "plant" => Kind::Plant,
            "key-table" => Kind::KeyTable,
            "key-column" => Kind::KeyColumn,
            "key-row" => Kind::KeyRow,
            _ => Kind::Type(s.strip_prefix("type:")?.to_string()),
        })
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Kind::Type(c) => write!(f, "type:{c}"),
            Kind::Material => f.write_str("material"),
            Kind::Picture => f.write_str("picture"),
            Kind::Cloud => f.write_str("cloud"),
            Kind::Cad => f.write_str("cad"),
            Kind::Family => f.write_str("family"),
            Kind::Parameter => f.write_str("parameter"),
            Kind::ViewFilter => f.write_str("view-filter"),
            Kind::ViewTemplate => f.write_str("view-template"),
            Kind::Phase => f.write_str("phase"),
            Kind::PhaseFilter => f.write_str("phase-filter"),
            Kind::OptionSet => f.write_str("option-set"),
            Kind::DesignOption => f.write_str("design-option"),
            Kind::FamilyType => f.write_str("family-type"),
            Kind::FamilyParameter => f.write_str("family-parameter"),
            Kind::LinePattern => f.write_str("line-pattern"),
            Kind::LineStyle => f.write_str("line-style"),
            Kind::FillPattern => f.write_str("fill-pattern"),
            Kind::FilledRegionType => f.write_str("filled-region-type"),
            Kind::DetailGroup => f.write_str("detail-group"),
            Kind::ModelGroup => f.write_str("model-group"),
            Kind::TextType => f.write_str("text-type"),
            Kind::ViewportType => f.write_str("viewport-type"),
            Kind::ReinforcementPreset => f.write_str("reinforcement-preset"),
            Kind::DimensionType => f.write_str("dimension-type"),
            Kind::SpotCoordinateType => f.write_str("spot-coordinate-type"),
            Kind::SpotElevationType => f.write_str("spot-elevation-type"),
            Kind::LevelType => f.write_str("level-type"),
            Kind::TagType => f.write_str("tag-type"),
            Kind::SectionType => f.write_str("section-type"),
            Kind::ElevationType => f.write_str("elevation-type"),
            Kind::GridType => f.write_str("grid-type"),
            Kind::Voltage => f.write_str("voltage"),
            Kind::DistributionSystem => f.write_str("distribution-system"),
            Kind::WireType => f.write_str("wire-type"),
            Kind::AreaSet => f.write_str("area-set"),
            Kind::AreaType => f.write_str("area-type"),
            Kind::TitleBlock => f.write_str("title-block"),
            Kind::Standard => f.write_str("standard"),
            Kind::Dictionary => f.write_str("dictionary"),
            Kind::Location => f.write_str("location"),
            Kind::CoordinatePoint => f.write_str("coordinate-point"),
            Kind::PrintSet => f.write_str("print-set"),
            Kind::PublishSet => f.write_str("publish-set"),
            Kind::RevisionNumbering => f.write_str("revision-numbering"),
            Kind::RevisionSystem => f.write_str("revision-system"),
            Kind::PlantDatabase => f.write_str("plant-database"),
            Kind::Plant => f.write_str("plant"),
            Kind::Classification => f.write_str("classification"),
            Kind::KeyTable => f.write_str("key-table"),
            Kind::KeyColumn => f.write_str("key-column"),
            Kind::KeyRow => f.write_str("key-row"),
            Kind::BrowserScheme => f.write_str("browser-scheme"),
        }
    }
}

impl Serialize for Kind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Kind, D::Error> {
        let s = String::deserialize(d)?;
        Kind::parse(&s).ok_or_else(|| de::Error::custom(format!("`{s}` isn't a kind of library entry")))
    }
}

/// A library entry: what it is, its name, its GUID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub kind: Kind,
    pub name: String,
    pub guid: Guid,
}

/// A part of a library entry, with an id and a GUID of its own that it holds itself, kept while it stays where it is
/// in its list: a type's layer, a family's form, plan symbol or connector. `what` it is, what it's `of` and its place there.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub what: &'static str,
    pub of: String,
    /// The name of the type or family it's of.
    pub owner: String,
    pub index: usize,
    pub guid: Guid,
}

impl Part {
    /// As messages and listings name it: `layer 2 of wall type Exterior - 300mm`.
    pub fn name(&self) -> String {
        format!("{} {} of {}", self.what, self.index + 1, self.of)
    }
}

/// Something that holds its own id and GUID: a [`Part`].
pub trait HasPart {
    fn ident(&mut self) -> (&mut Id, &mut Guid);
}

impl HasPart for crate::model::Layer {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::Form {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::RefPlane {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::RefLine {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::ModelLine {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::truss::Web {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::FamilyDimension {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::Connector {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::sketch::SketchLine {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::model::ShapePoint {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::model::ContourLabel {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::model::SplitLine {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::NestedFamily {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::NestedInstance {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl HasPart for crate::family::Symbol {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

/// `new`, the list that replaces `old` (a type's layers, a family's forms), each without an id of its own taking the id
/// and the GUID of the one at its place in `old`: what stays where it was keeps them.
pub fn keep_parts<T: HasPart>(old: &mut [T], new: &mut [T]) {
    for (o, n) in old.iter_mut().zip(new.iter_mut()) {
        let ((oid, ogid), (nid, ngid)) = (o.ident(), n.ident());
        if crate::ids::unset(nid) && ngid.is_nil() {
            (*nid, *ngid) = (*oid, *ogid);
        }
    }
}

/// [`keep_parts`] for what dimensions and paint name by its GUID (a family's forms, planes and lines, a sketch's lines): each of
/// `new` without an id of its own takes those of the one of `old` it is by what it says, not by its place, so one taken away or put
/// in before others never hands its own to the next. `same` says two say the same, `like` that they are one all the same where
/// the list grew or shrank. One changed where as many stand between those that stayed is the one at its place; what can't be
/// told is new.
pub fn keep_known_parts<T: HasPart + Clone>(old: &[T], new: &mut [T], same: impl Fn(&T, &T) -> bool, like: impl Fn(&T, &T) -> bool) {
    let ident = |t: &T| {
        let mut t = t.clone();
        let (id, guid) = t.ident();
        (*id, *guid)
    };
    let given: Vec<(Id, Guid)> = new.iter().map(ident).collect();
    let taken = |(id, guid): (Id, Guid)| given.iter().any(|(i, g)| (!crate::ids::unset(i) && *i == id) || (!g.is_nil() && *g == guid));
    let was: Vec<(usize, (Id, Guid))> = old.iter().map(ident).enumerate().filter(|(_, o)| !taken(*o)).collect();
    let open: Vec<usize> = (0..new.len()).filter(|k| given.get(*k).is_some_and(|(i, g)| crate::ids::unset(i) && g.is_nil())).collect();
    if was.is_empty() || open.is_empty() {
        return;
    }
    let two = |i: usize, j: usize| Some((old.get(was.get(i)?.0)?, new.get(*open.get(j)?)?));
    // Each pair compared once: a form's sketch is not a cheap thing to compare.
    let alike: Vec<Vec<bool>> =
        (0..was.len()).map(|i| (0..open.len()).map(|j| two(i, j).is_some_and(|(o, n)| same(o, n))).collect()).collect();
    let exact = |i: usize, j: usize| alike.get(i).and_then(|row| row.get(j)).copied().unwrap_or(false);
    let mut pairs = in_order(was.len(), open.len(), |i, j| exact(i, j).then_some(1));
    // Those that stayed in their order hold the gaps between them; one moved past others is itself still.
    let stayed = pairs.clone();
    for j in 0..open.len() {
        if !pairs.iter().any(|(_, b)| *b == j)
            && let Some(i) = (0..was.len()).find(|i| exact(*i, j) && !pairs.iter().any(|(a, _)| a == i))
        {
            pairs.push((i, j));
        }
    }
    let ends = stayed.iter().copied().chain(std::iter::once((was.len(), open.len())));
    let (mut from, mut found) = ((0, 0), Vec::new());
    for (i, j) in ends {
        let left: Vec<usize> = (from.0..i).filter(|a| !pairs.iter().any(|(x, _)| x == a)).collect();
        let come: Vec<usize> = (from.1..j).filter(|b| !pairs.iter().any(|(_, y)| y == b)).collect();
        if left.len() == come.len() {
            found.extend(left.into_iter().zip(come));
        } else {
            let one = |a: usize, b: usize| Some((*left.get(a)?, *come.get(b)?));
            let known = in_order(left.len(), come.len(), |a, b| {
                one(a, b).and_then(|(a, b)| two(a, b)).is_some_and(|(o, n)| like(o, n)).then_some(1)
            });
            found.extend(known.into_iter().filter_map(|(a, b)| one(a, b)));
        }
        from = (i + 1, j + 1);
    }
    pairs.extend(found);
    let pairs: Vec<(usize, (Id, Guid))> = pairs.into_iter().filter_map(|(i, j)| Some((*open.get(j)?, was.get(i)?.1))).collect();
    for (k, (id, guid)) in pairs {
        if let Some(n) = new.get_mut(k) {
            let (nid, nguid) = n.ident();
            (*nid, *nguid) = (id, guid);
        }
    }
}

/// The pairs of `n` things and `m` others that weigh most in all, in the order both run: `weigh` says what a pair is worth, none for one
/// that can't be.
fn in_order(n: usize, m: usize, weigh: impl Fn(usize, usize) -> Option<u32>) -> Vec<(usize, usize)> {
    // `best[i][j]` for the things from the i-th and the j-th on.
    let mut best = vec![vec![0u32; m + 1]; n + 1];
    let at = |best: &[Vec<u32>], i: usize, j: usize| best.get(i).and_then(|row| row.get(j)).copied().unwrap_or(0);
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let both = weigh(i, j).map_or(0, |w| w + at(&best, i + 1, j + 1));
            let most = both.max(at(&best, i + 1, j)).max(at(&best, i, j + 1));
            if let Some(cell) = best.get_mut(i).and_then(|row| row.get_mut(j)) {
                *cell = most;
            }
        }
    }
    let (mut i, mut j, mut pairs) = (0, 0, Vec::new());
    while i < n && j < m {
        if weigh(i, j).is_some_and(|w| w + at(&best, i + 1, j + 1) == at(&best, i, j)) {
            pairs.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if at(&best, i + 1, j) == at(&best, i, j) {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// The layers of `old` found again in `new`, a list that takes its place, both in order: `(place in old, place in new)`. A layer
/// is the one of the same GUID, else one that does the same in the same material, of the same thickness rather than another.
pub(crate) fn same_layers(old: &[Layer], new: &[Layer]) -> Vec<(usize, usize)> {
    let named = |l: &Layer| !l.guid.is_nil() && old.iter().any(|o| o.guid == l.guid) && new.iter().any(|n| n.guid == l.guid);
    in_order(old.len(), new.len(), |i, j| {
        let (o, n) = (old.get(i)?, new.get(j)?);
        if named(o) || named(n) {
            return (o.guid == n.guid).then_some(1000);
        }
        (o.function == n.function && o.material == n.material).then(|| 4 + u32::from(o.thickness == n.thickness))
    })
}

/// [`keep_parts`] for a type's layers: each of `new` without an id of its own takes those of the layer of `old` it is, by what it does and is
/// made of before by its place, so a layer put in before others leaves them theirs, and what names one (a dimension, a tag) names it still. Layers alike are told
/// apart by their order: a list read back with its ids or GUIDs is exact.
pub fn keep_layers(old: &[crate::model::Layer], new: &mut [crate::model::Layer]) {
    use crate::model::Layer;
    // One named by its id alone or its GUID alone is that layer in both.
    for o in old {
        let (id, guid) = (|l: &Layer| !crate::ids::unset(&l.id) && l.id == o.id, |l: &Layer| !l.guid.is_nil() && l.guid == o.guid);
        if new.iter().filter(|l| id(l) || guid(l)).count() == 1
            && let Some(l) = new.iter_mut().find(|l| (id(l) && l.guid.is_nil()) || (guid(l) && crate::ids::unset(&l.id)))
        {
            (l.id, l.guid) = (o.id, o.guid);
        }
    }
    let free = |l: &Layer| crate::ids::unset(&l.id) && l.guid.is_nil();
    // A layer given by its id or GUID is that one, and no other's.
    let given = |o: &Layer| new.iter().any(|n| (!crate::ids::unset(&n.id) && n.id == o.id) || (!n.guid.is_nil() && n.guid == o.guid));
    let old: Vec<&Layer> = old.iter().filter(|o| !given(o)).collect();
    let open: Vec<usize> = (0..new.len()).filter(|k| new.get(*k).is_some_and(free)).collect();
    let two = |i: usize, j: usize| Some((*old.get(i)?, new.get(*open.get(j)?)?));
    // The same still: it does what it did, of what it was made of.
    let exact = |i: usize, j: usize| two(i, j).is_some_and(|(o, n)| o.material == n.material && o.function == n.function);
    let thick = |i: usize, j: usize| u32::from(two(i, j).is_some_and(|(o, n)| o.thickness == n.thickness));
    let stayed = in_order(old.len(), open.len(), |i, j| exact(i, j).then(|| 16 + thick(i, j)));
    // One moved past others is still itself, so an assembly turned inside out keeps every layer.
    let mut moved: Vec<(usize, usize)> = Vec::new();
    let taken = |moved: &[(usize, usize)], i: Option<usize>, j: Option<usize>| {
        stayed.iter().chain(moved).any(|(a, b)| i.is_some_and(|i| *a == i) || j.is_some_and(|j| *b == j))
    };
    for j in 0..open.len() {
        if taken(&moved, None, Some(j)) {
            continue;
        }
        let like = (0..old.len()).filter(|i| exact(*i, j) && !taken(&moved, Some(*i), None));
        if let Some(i) = like.min_by_key(|i| (i.abs_diff(j), 1 - thick(*i, j))) {
            moved.push((i, j));
        }
    }
    // What is left, between those that stayed: made of something else or doing something else at its place.
    const HELD: u32 = 1 << 16;
    let all = in_order(old.len(), open.len(), |i, j| {
        if stayed.contains(&(i, j)) {
            return Some(HELD);
        }
        if taken(&moved, Some(i), Some(j)) {
            return None;
        }
        let (o, n) = two(i, j)?;
        let kind = match (o.material == n.material, o.function == n.function) {
            (true, _) => 10,
            (false, true) => 6,
            (false, false) => 2,
        };
        Some(kind + thick(i, j))
    });
    let pairs: Vec<(usize, Id, Guid)> =
        (all.into_iter().chain(moved)).filter_map(|(i, j)| Some((*open.get(j)?, old.get(i)?.id, old.get(i)?.guid))).collect();
    for (k, id, guid) in pairs {
        if let Some(n) = new.get_mut(k) {
            (n.id, n.guid) = (id, guid);
        }
    }
}

/// The library's parts by id, in chunks of ids that copies of the model share (a project's sketch lines are parts, a
/// hundred thousand of them in a big one), and their ids by GUID.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    chunks: BTreeMap<Id, Arc<BTreeMap<Id, Part>>>,
    guids: BTreeMap<u16, Arc<HashMap<Guid, Id>>>,
    /// The GUIDs more than one part holds (out of step, for the sync to put right), with all their parts.
    shared: Arc<BTreeMap<Guid, std::collections::BTreeSet<Id>>>,
    len: usize,
}

const PART_CHUNK: u32 = 10;

fn guid_bucket(g: Guid) -> u16 {
    (g.as_u128() >> 116) as u16
}

impl Parts {
    pub fn get(&self, id: Id) -> Option<&Part> {
        self.chunks.get(&(id >> PART_CHUNK))?.get(&id)
    }

    pub fn contains_key(&self, id: Id) -> bool {
        self.get(id).is_some()
    }

    /// In order of id.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (Id, &Part)> {
        self.chunks.values().flat_map(|c| c.iter().map(|(id, p)| (*id, p)))
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn first_id(&self) -> Option<Id> {
        self.iter().next().map(|(id, _)| id)
    }

    pub fn last_id(&self) -> Option<Id> {
        self.iter().next_back().map(|(id, _)| id)
    }

    /// The id of a part of GUID `g`.
    pub fn by_guid(&self, g: Guid) -> Option<Id> {
        self.guids.get(&guid_bucket(g))?.get(&g).copied()
    }

    pub fn insert(&mut self, id: Id, p: Part) {
        let g = p.guid;
        if let Some(old) = Arc::make_mut(self.chunks.entry(id >> PART_CHUNK).or_default()).insert(id, p) {
            self.forget_guid(old.guid, id);
        } else {
            self.len += 1;
        }
        let index = Arc::make_mut(self.guids.entry(guid_bucket(g)).or_default());
        match index.get(&g) {
            Some(&other) if other != id => {
                Arc::make_mut(&mut self.shared).entry(g).or_default().extend([other, id]);
            }
            _ => {
                index.insert(g, id);
            }
        }
    }

    pub fn remove(&mut self, id: Id) -> Option<Part> {
        let chunk = self.chunks.get_mut(&(id >> PART_CHUNK))?;
        if !chunk.contains_key(&id) {
            return None;
        }
        let p = Arc::make_mut(chunk).remove(&id)?;
        if chunk.is_empty() {
            self.chunks.remove(&(id >> PART_CHUNK));
        }
        self.len -= 1;
        self.forget_guid(p.guid, id);
        Some(p)
    }

    /// Whether more than one part holds GUID `g`.
    pub fn is_shared(&self, g: Guid) -> bool {
        self.shared.contains_key(&g)
    }

    /// The ids whose parts aren't the same in `other`: there in one and not the other, or not equal. Only the chunks the
    /// two don't share are looked at.
    pub fn differing(&self, other: &Parts) -> std::collections::BTreeSet<Id> {
        let mut out = std::collections::BTreeSet::new();
        let keys: std::collections::BTreeSet<&Id> = self.chunks.keys().chain(other.chunks.keys()).collect();
        for k in keys {
            match (self.chunks.get(k), other.chunks.get(k)) {
                (Some(a), Some(b)) if Arc::ptr_eq(a, b) => {}
                (a, b) => {
                    let (a, b) = (a.map(|c| c.as_ref()), b.map(|c| c.as_ref()));
                    for id in a.into_iter().flat_map(|c| c.keys()).chain(b.into_iter().flat_map(|c| c.keys())) {
                        if a.and_then(|c| c.get(id)) != b.and_then(|c| c.get(id)) {
                            out.insert(*id);
                        }
                    }
                }
            }
        }
        out
    }

    /// GUID `g` no longer part `id`'s; another part that holds it keeps it.
    fn forget_guid(&mut self, g: Guid, id: Id) {
        let mut next = None;
        if self.shared.contains_key(&g) {
            let shared = Arc::make_mut(&mut self.shared);
            if let Some(set) = shared.get_mut(&g) {
                set.remove(&id);
                next = set.iter().next().copied();
                if set.len() < 2 {
                    shared.remove(&g);
                }
            }
        }
        let b = guid_bucket(g);
        let Some(index) = self.guids.get_mut(&b) else { return };
        if index.get(&g) != Some(&id) && next.is_none() {
            return;
        }
        let index = Arc::make_mut(index);
        match next {
            Some(other) => {
                index.insert(g, other);
            }
            None => {
                index.remove(&g);
            }
        }
        if index.is_empty() {
            self.guids.remove(&b);
        }
    }
}

impl PartialEq for Parts {
    fn eq(&self, other: &Parts) -> bool {
        self.len == other.len
            && self.chunks.len() == other.chunks.len()
            && self.chunks.iter().zip(&other.chunks).all(|((k, a), (l, b))| k == l && (Arc::ptr_eq(a, b) || a == b))
    }
}

impl FromIterator<(Id, Part)> for Parts {
    fn from_iter<I: IntoIterator<Item = (Id, Part)>>(iter: I) -> Parts {
        let mut parts = Parts::default();
        for (id, p) in iter {
            parts.insert(id, p);
        }
        parts
    }
}

/// The library's ids and GUIDs, by id; in a file, an object of ids. Its parts' too, which they hold themselves.
#[derive(Clone, Debug, Default)]
pub struct Library {
    by_id: BTreeMap<Id, Entry>,
    by_name: BTreeMap<(Kind, String), Id>,
    by_guid: HashMap<Guid, Id>,
    parts: Parts,
    /// The lowest id this library has held, entry or part, even if it has none now (0 before any): new ids count down from
    /// below it, so an id of something deleted isn't given again while the project is open. A file holds the ids in use,
    /// not this.
    lowest: Id,
}

impl PartialEq for Library {
    fn eq(&self, other: &Library) -> bool {
        self.by_id == other.by_id
    }
}

impl Library {
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = (Id, &Entry)> {
        self.by_id.iter().map(|(id, e)| (*id, e))
    }

    pub fn get(&self, id: Id) -> Option<&Entry> {
        self.by_id.get(&id)
    }

    /// Whether an entry or a part has id `id`.
    pub fn taken(&self, id: Id) -> bool {
        self.by_id.contains_key(&id) || self.parts.contains_key(id)
    }

    pub fn part(&self, id: Id) -> Option<&Part> {
        self.parts.get(id)
    }

    pub fn parts(&self) -> impl Iterator<Item = (Id, &Part)> {
        self.parts.iter()
    }

    /// The part of GUID `g`, and its id.
    pub fn part_by_guid(&self, g: Guid) -> Option<(Id, &Part)> {
        let id = self.parts.by_guid(g)?;
        Some((id, self.parts.get(id)?))
    }

    /// The id of `kind` `name`.
    pub fn id(&self, kind: &Kind, name: &str) -> Option<Id> {
        self.by_name.get(&(kind.clone(), name.to_string())).copied()
    }

    /// The GUID of `kind` `name`.
    pub fn guid(&self, kind: &Kind, name: &str) -> Option<Guid> {
        self.id(kind, name).and_then(|id| self.by_id.get(&id)).map(|e| e.guid)
    }

    /// The entry of GUID `g`, and its id.
    pub fn by_guid(&self, g: Guid) -> Option<(Id, &Entry)> {
        let id = *self.by_guid.get(&g)?;
        Some((id, self.by_id.get(&id)?))
    }

    pub fn first_id(&self) -> Option<Id> {
        self.by_id.keys().next().copied()
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Puts an entry at `id`; an error if its id, its name or its GUID is another's.
    pub fn insert(&mut self, id: Id, e: Entry) -> Result<(), String> {
        if self.by_id.contains_key(&id) {
            return Err(format!("two library entries have the id {id}"));
        }
        if let Some(other) = self.by_guid.get(&e.guid) {
            return Err(format!("library entries {other} and {id} have the same GUID {}", e.guid));
        }
        if self.by_name.contains_key(&(e.kind.clone(), e.name.clone())) {
            return Err(format!("two {}s are named `{}` in the library", e.kind.label(), e.name));
        }
        self.by_name.insert((e.kind.clone(), e.name.clone()), id);
        self.by_guid.insert(e.guid, id);
        self.by_id.insert(id, e);
        self.lowest = self.lowest_id().unwrap_or(id);
        Ok(())
    }

    /// The lowest id an entry or a part has, or has had.
    fn lowest_id(&self) -> Option<Id> {
        let held = self.by_id.keys().next().copied().into_iter().chain(self.parts.first_id());
        held.chain((self.lowest != 0).then_some(self.lowest)).min()
    }

    /// Ids down to `id` are held by something, so new ones count down from below it.
    fn hold(&mut self, id: Id) {
        self.lowest = if self.lowest == 0 { id } else { self.lowest.min(id) };
    }

    fn remove(&mut self, id: Id) {
        if let Some(e) = self.by_id.remove(&id) {
            self.by_name.remove(&(e.kind, e.name));
            self.by_guid.remove(&e.guid);
        }
    }

    /// `kind` `old` is called `new` now: the same entry, its id and GUID kept.
    pub fn renamed(&mut self, kind: &Kind, old: &str, new: &str) {
        if old == new {
            return;
        }
        let Some(id) = self.id(kind, old) else { return };
        if let Some(e) = self.by_id.get_mut(&id) {
            self.by_name.remove(&(kind.clone(), old.to_string()));
            e.name = new.to_string();
            self.by_name.insert((kind.clone(), new.to_string()), id);
        }
    }

    /// Move the entries together so two shared parameters may exchange names on reload.
    pub(crate) fn rename_family_parameters(&mut self, family: &str, names: &crate::family::reload::ReloadNames) {
        let kind = Kind::FamilyParameter;
        let mut moved = Vec::new();
        for old in &names.replaced {
            if let Some(id) = self.id(&kind, &format!("{family}: {old}")) {
                self.remove(id);
            }
        }
        for (from, to) in &names.renamed {
            if let Some(id) = self.by_name.remove(&(kind.clone(), format!("{family}: {from}"))) {
                moved.push((id, format!("{family}: {to}")));
            }
        }
        for (id, name) in moved {
            // A parameter removed in this reload may have held the destination name.
            if let Some(displaced) = self.id(&kind, &name) {
                self.remove(displaced);
            }
            if let Some(e) = self.by_id.get_mut(&id) {
                e.name.clone_from(&name);
                self.by_name.insert((kind.clone(), name), id);
            }
        }
    }

    /// The design options of set `old` are of set `new` now.
    pub fn set_renamed(&mut self, old: &str, new: &str) {
        self.owner_renamed(&Kind::DesignOption, old, new);
        self.renamed(&Kind::OptionSet, old, new);
    }

    /// The types and parameters of family `old` are of family `new` now.
    pub fn family_renamed(&mut self, old: &str, new: &str) {
        self.owner_renamed(&Kind::FamilyType, old, new);
        self.owner_renamed(&Kind::FamilyParameter, old, new);
        self.renamed(&Kind::Family, old, new);
    }

    /// The columns and the rows of key table `old` are of table `new` now.
    pub fn key_table_renamed(&mut self, old: &str, new: &str) {
        self.owner_renamed(&Kind::KeyColumn, old, new);
        self.owner_renamed(&Kind::KeyRow, old, new);
        self.renamed(&Kind::KeyTable, old, new);
    }

    /// The entries of `kind` named `old: …` are named `new: …` now.
    fn owner_renamed(&mut self, kind: &Kind, old: &str, new: &str) {
        let prefix = format!("{old}: ");
        let names: Vec<String> = self.by_name.keys().filter(|(k, n)| k == kind && n.starts_with(&prefix)).map(|(_, n)| n.clone()).collect();
        for n in names {
            let rest = n.get(prefix.len()..).unwrap_or_default().to_string();
            self.renamed(kind, &n, &format!("{new}: {rest}"));
        }
    }
}

impl Serialize for Library {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.by_id.iter().map(|(id, e)| (id.to_string(), e)))
    }
}

impl<'de> Deserialize<'de> for Library {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Library, D::Error> {
        let raw = BTreeMap::<String, Entry>::deserialize(d)?;
        let mut out = Library::default();
        for (k, e) in raw {
            let id: Id = k.parse().map_err(|_| de::Error::custom(format!("`{k}` isn't a library id")))?;
            if e.guid.pending().is_some() {
                return Err(de::Error::custom(format!("library entry {id}: its GUID is a number")));
            }
            out.insert(id, e).map_err(de::Error::custom)?;
        }
        Ok(out)
    }
}

/// What Purge Unused may take out, as a command names it: `type` (every kind of type, and a family's types), `family`, `material`,
/// `picture`, `filter` and `template`. A title block is a family, purged as one.
pub const PURGE_KINDS: [&str; 6] = ["type", "family", "material", "picture", "filter", "template"];

impl Model {
    /// How many times something names each library entry: an element its type or family, a type's layer its material, a material
    /// its picture, a view its template and filters. An entry nothing names is unused.
    /// ponytail: counted on a copy of the model (the visitor takes `&mut`); a read-only visitor if purging a huge project is slow.
    pub fn library_uses(&self) -> BTreeMap<(Kind, String), usize> {
        let mut uses = BTreeMap::new();
        self.clone().lib_refs_mut(&mut |kind, name| *uses.entry((kind.clone(), name.clone())).or_insert(0) += 1);
        uses
    }

    /// Takes entry `name` of `kind` out of the project: false where there is none, or where it isn't one a project can lose
    /// (a phase, a parameter, an option: they have commands of their own).
    pub fn remove_entry(&mut self, kind: &Kind, name: &str) -> bool {
        use crate::model::RUN_CATEGORIES;
        match kind {
            Kind::Type(category) => match category.as_str() {
                "wall" => self.types.wall.remove(name).is_some(),
                "floor" | "hardscape" => self.types.floor.remove(name).is_some(),
                "door" => self.types.door.remove(name).is_some(),
                "window" => self.types.window.remove(name).is_some(),
                "column" => self.types.column.remove(name).is_some(),
                "roof" => self.types.roof.remove(name).is_some(),
                "ceiling" => self.types.ceiling.remove(name).is_some(),
                "railing" => self.types.railing.remove(name).is_some(),
                "room" => self.types.room.remove(name).is_some(),
                "sheet" => self.types.sheet.remove(name).is_some(),
                "stair" => self.types.stair.remove(name).is_some(),
                "ramp" => self.types.ramp.remove(name).is_some(),
                "curtainpanel" => self.types.curtain_panel.remove(name).is_some(),
                "mullion" => self.types.mullion.remove(name).is_some(),
                "cornermullion" => self.types.corner_mullion.remove(name).is_some(),
                "fascia" => self.types.fascia.remove(name).is_some(),
                "gutter" => self.types.gutter.remove(name).is_some(),
                "downspout" => self.types.downspout.remove(name).is_some(),
                "creeper" => self.types.creeper.remove(name).is_some(),
                "framing" => self.types.framing.remove(name).is_some(),
                "framingsystem" => self.types.framing_system.remove(name).is_some(),
                "truss" => self.types.truss.remove(name).is_some(),
                "structuralcolumn" => self.types.structural_column.remove(name).is_some(),
                "footing" => self.types.footing.remove(name).is_some(),
                "toposolid" => self.types.toposolid.remove(name).is_some(),
                "soffit" => self.types.soffit.remove(name).is_some(),
                run if RUN_CATEGORIES.contains(&run) => self.types.runs.get_mut(run).is_some_and(|t| t.remove(name).is_some()),
                _ => false,
            },
            Kind::Family => self.families.remove(name).is_some(),
            Kind::FamilyType => {
                name.split_once(": ").is_some_and(|(f, t)| self.families.get_mut(f).is_some_and(|fam| fam.types.remove(t).is_some()))
            }
            Kind::Material => self.materials.remove(name).is_some(),
            Kind::Picture => {
                self.pdfs.remove(name);
                self.images.remove(name).is_some()
            }
            Kind::ViewFilter => self.view_filters.remove(name).is_some(),
            Kind::ViewTemplate => self.view_templates.remove(name).is_some(),
            Kind::TitleBlock => self.title_blocks.remove(name).is_some(),
            Kind::GridType => self.grid_types.remove(name).is_some(),
            Kind::ViewportType => self.viewport_types.remove(name).is_some(),
            _ => false,
        }
    }

    /// Entry `from` of `kind` held as `to` now, for a rename: a type of a category or a family's (`family: type`). Whether there
    /// was one to move; what names it is left to the caller.
    pub fn move_entry(&mut self, kind: &Kind, from: &str, to: &str) -> bool {
        use crate::model::RUN_CATEGORIES;
        fn mv<T>(map: &mut BTreeMap<String, T>, from: &str, to: &str) -> bool {
            match map.remove(from) {
                Some(t) => {
                    map.insert(to.to_string(), t);
                    true
                }
                None => false,
            }
        }
        match kind {
            Kind::Type(category) => match category.as_str() {
                "wall" => mv(&mut self.types.wall, from, to),
                "floor" | "hardscape" => mv(&mut self.types.floor, from, to),
                "door" => mv(&mut self.types.door, from, to),
                "window" => mv(&mut self.types.window, from, to),
                "column" => mv(&mut self.types.column, from, to),
                "roof" => mv(&mut self.types.roof, from, to),
                "ceiling" => mv(&mut self.types.ceiling, from, to),
                "railing" => mv(&mut self.types.railing, from, to),
                "room" => mv(&mut self.types.room, from, to),
                "sheet" => mv(&mut self.types.sheet, from, to),
                "stair" => mv(&mut self.types.stair, from, to),
                "ramp" => mv(&mut self.types.ramp, from, to),
                "curtainpanel" => mv(&mut self.types.curtain_panel, from, to),
                "mullion" => mv(&mut self.types.mullion, from, to),
                "cornermullion" => mv(&mut self.types.corner_mullion, from, to),
                "fascia" => mv(&mut self.types.fascia, from, to),
                "gutter" => mv(&mut self.types.gutter, from, to),
                "downspout" => mv(&mut self.types.downspout, from, to),
                "creeper" => mv(&mut self.types.creeper, from, to),
                "framing" => mv(&mut self.types.framing, from, to),
                "framingsystem" => mv(&mut self.types.framing_system, from, to),
                "truss" => mv(&mut self.types.truss, from, to),
                "structuralcolumn" => mv(&mut self.types.structural_column, from, to),
                "footing" => mv(&mut self.types.footing, from, to),
                "toposolid" => mv(&mut self.types.toposolid, from, to),
                "soffit" => mv(&mut self.types.soffit, from, to),
                run if RUN_CATEGORIES.contains(&run) => self.types.runs.get_mut(run).is_some_and(|t| mv(t, from, to)),
                _ => false,
            },
            Kind::FamilyType => match (from.split_once(": "), to.split_once(": ")) {
                (Some((f, old)), Some((g, new))) if f == g => {
                    for h in self.heads_mut().filter(|h| h.family == f && h.type_name.as_deref() == Some(old)) {
                        h.type_name = Some(new.to_string());
                    }
                    self.families.get_mut(f).is_some_and(|fam| mv(&mut fam.types, old, new))
                }
                _ => false,
            },
            Kind::GridType => mv(&mut self.grid_types, from, to),
            Kind::ViewportType => mv(&mut self.viewport_types, from, to),
            _ => false,
        }
    }

    /// The annotation families the project's types of marks are drawn by: section, elevation, level, spot, grid, tag and
    /// viewport types'.
    pub(crate) fn heads_mut(&mut self) -> impl Iterator<Item = &mut crate::headings::HeadingFamily> {
        let sections = self.section_types.values_mut().flat_map(|t| [&mut t.heading.family, &mut t.start_family, &mut t.end_family]);
        sections
            .chain(self.elevation_types.values_mut().map(|t| &mut t.heading.family))
            .chain(self.level_types.values_mut().map(|t| &mut t.heading.family))
            .chain(self.spot_elevation_types.values_mut().map(|t| &mut t.heading.family))
            .chain(self.grid_types.values_mut().map(|t| &mut t.heading.family))
            .chain(self.tag_types.values_mut().map(|t| &mut t.family))
            .chain(self.viewport_types.values_mut().map(|t| &mut t.title_family))
            .flatten()
    }

    /// The entries of `kinds` (see [`PURGE_KINDS`]) nothing names, as one pass of Purge Unused would take them out. Each
    /// category keeps a type (its default's, else its first) and each family a type, so that a tool still has one to place; a
    /// family that goes takes its types with it. What a pass takes out may leave more unused, which the next pass finds.
    pub fn unused_entries(&self, kinds: &[&str]) -> Vec<(Kind, String)> {
        let uses = self.library_uses();
        let has = |kind: &str| kinds.contains(&kind);
        let unused = |k: &Kind, n: &str| !uses.contains_key(&(k.clone(), n.to_string()));
        let mut out: Vec<(Kind, String)> = Vec::new();
        let all = self.library_names();
        // Types by category: all of a category's unused ones but one, when none of its types is used.
        let mut categories: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (kind, name) in &all {
            if let Kind::Type(c) = kind {
                categories.entry(c.as_str()).or_default().push(name);
            }
        }
        if has("type") {
            for (category, names) in categories {
                let kind = Kind::Type(category.to_string());
                let mut gone: Vec<&str> = names.iter().copied().filter(|n| unused(&kind, n)).collect();
                if gone.len() == names.len() {
                    let keep = self.default_type(category).filter(|d| gone.contains(d)).or(gone.first().copied());
                    gone.retain(|n| Some(*n) != keep);
                }
                out.extend(gone.into_iter().map(|n| (kind.clone(), n.to_string())));
            }
        }
        let families_gone: Vec<&str> = if has("family") {
            self.families.keys().map(String::as_str).filter(|f| unused(&Kind::Family, f)).collect()
        } else {
            Vec::new()
        };
        out.extend(families_gone.iter().map(|f| (Kind::Family, f.to_string())));
        if has("type") {
            for (family, fam) in self.families.iter().filter(|(f, _)| !families_gone.contains(&f.as_str())) {
                let full = |t: &str| format!("{family}: {t}");
                let mut gone: Vec<&str> = fam.types.keys().map(String::as_str).filter(|t| unused(&Kind::FamilyType, &full(t))).collect();
                if gone.len() == fam.types.len() {
                    gone.pop();
                }
                out.extend(gone.into_iter().map(|t| (Kind::FamilyType, full(t))));
            }
        }
        for (kind, name, wanted) in all.iter().filter_map(|(k, n)| {
            Some((
                k,
                n,
                match k {
                    Kind::Material => "material",
                    Kind::Picture => "picture",
                    Kind::ViewFilter => "filter",
                    Kind::ViewTemplate => "template",
                    Kind::TitleBlock => "titleblock",
                    _ => return None,
                },
            ))
        }) {
            if has(wanted) && unused(kind, name) {
                out.push((kind.clone(), name.clone()));
            }
        }
        out
    }
}

impl Model {
    /// Every entry the library has now, by what it is and its name.
    pub fn library_names(&self) -> Vec<(Kind, String)> {
        let mut out = Vec::new();
        let mut add = |kind: Kind, names: &mut dyn Iterator<Item = &String>| out.extend(names.map(|n| (kind.clone(), n.clone())));
        let t = &self.types;
        add(Kind::Type("wall".into()), &mut t.wall.keys());
        add(Kind::Type("floor".into()), &mut t.floor.keys());
        add(Kind::Type("door".into()), &mut t.door.keys());
        add(Kind::Type("window".into()), &mut t.window.keys());
        add(Kind::Type("column".into()), &mut t.column.keys());
        add(Kind::Type("roof".into()), &mut t.roof.keys());
        add(Kind::Type("ceiling".into()), &mut t.ceiling.keys());
        add(Kind::Type("soffit".into()), &mut t.soffit.keys());
        add(Kind::Type("railing".into()), &mut t.railing.keys());
        add(Kind::Type("room".into()), &mut t.room.keys());
        add(Kind::Type("sheet".into()), &mut t.sheet.keys());
        add(Kind::Type("stair".into()), &mut t.stair.keys());
        add(Kind::Type("ramp".into()), &mut t.ramp.keys());
        add(Kind::Type("curtainpanel".into()), &mut t.curtain_panel.keys());
        add(Kind::Type("mullion".into()), &mut t.mullion.keys());
        add(Kind::Type("cornermullion".into()), &mut t.corner_mullion.keys());
        add(Kind::Type("fascia".into()), &mut t.fascia.keys());
        add(Kind::Type("gutter".into()), &mut t.gutter.keys());
        add(Kind::Type("downspout".into()), &mut t.downspout.keys());
        add(Kind::Type("creeper".into()), &mut t.creeper.keys());
        add(Kind::Type("framing".into()), &mut t.framing.keys());
        add(Kind::Type("framingsystem".into()), &mut t.framing_system.keys());
        add(Kind::Type("truss".into()), &mut t.truss.keys());
        add(Kind::Type("structuralcolumn".into()), &mut t.structural_column.keys());
        add(Kind::Type("footing".into()), &mut t.footing.keys());
        for (cat, types) in &t.runs {
            add(Kind::Type(cat.clone()), &mut types.keys());
        }
        add(Kind::Material, &mut self.materials.keys());
        add(Kind::Picture, &mut self.images.keys());
        add(Kind::Cloud, &mut self.clouds.keys());
        add(Kind::Cad, &mut self.cads.keys());
        add(Kind::Family, &mut self.families.keys());
        add(Kind::Parameter, &mut self.parameters.keys());
        add(Kind::Dictionary, &mut self.dictionaries.keys());
        add(Kind::Classification, &mut self.classification.tables.keys());
        add(Kind::KeyTable, &mut self.key_tables.keys());
        for (n, t) in &self.key_tables {
            add(Kind::KeyColumn, &mut t.columns.iter().map(|c| format!("{n}: {}", c.name)).collect::<Vec<_>>().iter());
            add(Kind::KeyRow, &mut t.rows.keys().map(|k| format!("{n}: {k}")).collect::<Vec<_>>().iter());
        }
        add(Kind::ViewFilter, &mut self.view_filters.keys());
        add(Kind::ViewTemplate, &mut self.view_templates.keys());
        add(Kind::Phase, &mut self.phases.iter());
        add(Kind::PhaseFilter, &mut self.phase_filters.keys());
        add(Kind::OptionSet, &mut self.option_sets.keys());
        let options: Vec<String> =
            self.option_sets.iter().flat_map(|(s, set)| set.options.iter().map(move |o| format!("{s}: {o}"))).collect();
        add(Kind::DesignOption, &mut options.iter());
        let types: Vec<String> = self.families.iter().flat_map(|(f, fam)| fam.types.keys().map(move |t| format!("{f}: {t}"))).collect();
        add(Kind::FamilyType, &mut types.iter());
        let params: Vec<String> =
            self.families.iter().flat_map(|(f, fam)| fam.parameters.iter().map(move |p| format!("{f}: {}", p.name))).collect();
        add(Kind::FamilyParameter, &mut params.iter());
        add(Kind::LinePattern, &mut self.line_patterns.keys());
        add(Kind::LineStyle, &mut self.line_styles.keys());
        add(Kind::FillPattern, &mut self.fill_patterns.keys());
        add(Kind::FilledRegionType, &mut self.region_types.keys());
        add(Kind::DetailGroup, &mut self.detail_groups.keys());
        add(Kind::ModelGroup, &mut self.model_groups.keys());
        add(Kind::TextType, &mut self.text_types.keys());
        add(Kind::ViewportType, &mut self.viewport_types.keys());
        add(Kind::ReinforcementPreset, &mut self.reinforcement.keys());
        add(Kind::DimensionType, &mut self.dimension_types.keys());
        add(Kind::SpotCoordinateType, &mut self.spot_coordinate_types.keys());
        add(Kind::SpotElevationType, &mut self.spot_elevation_types.keys());
        add(Kind::LevelType, &mut self.level_types.keys());
        add(Kind::TagType, &mut self.tag_types.keys());
        add(Kind::SectionType, &mut self.section_types.keys());
        add(Kind::ElevationType, &mut self.elevation_types.keys());
        add(Kind::GridType, &mut self.grid_types.keys());
        add(Kind::Voltage, &mut self.voltages.keys());
        add(Kind::DistributionSystem, &mut self.distribution_systems.keys());
        add(Kind::WireType, &mut self.wire_types.keys());
        add(Kind::AreaSet, &mut self.area_sets.keys());
        add(Kind::AreaType, &mut self.area_types.keys());
        add(Kind::TitleBlock, &mut self.title_blocks.keys());
        add(Kind::Standard, &mut self.standards.keys());
        add(Kind::Location, &mut std::iter::once(&self.coordinates.active).chain(self.coordinates.sites.keys()));
        let points = crate::coordinates::Point::ALL.map(|p| p.name().to_string());
        add(Kind::CoordinatePoint, &mut points.iter());
        add(Kind::PrintSet, &mut self.print_sets.keys());
        add(Kind::PublishSet, &mut self.publish_sets.keys());
        add(Kind::BrowserScheme, &mut self.browser_schemes.keys());
        add(Kind::PlantDatabase, &mut self.plant_databases.iter().map(|d| &d.name));
        let plants: Vec<String> =
            self.plant_databases.iter().flat_map(|d| d.entries.iter().map(move |e| format!("{}: {}", d.name, e.botanical))).collect();
        add(Kind::Plant, &mut plants.iter());
        add(Kind::RevisionNumbering, &mut self.revision_numberings.keys());
        add(Kind::RevisionSystem, &mut self.revision_systems.keys());
        out
    }

    /// Whether the library's ids and GUIDs are those of what the library has: none missing, none left over; and each part
    /// has an id and a GUID of its own, which no other thing has.
    /// [`Model::library_in_step`] of a model a command made of `before`, which was in step: when the settings didn't change,
    /// only what the command changed can put it out of step: an element whose sketch lines aren't the parts of their places
    /// (where the parts changed, each part that did is a changed element's line, its own or one it no longer has), or a new
    /// element on an id or a GUID a part has. Else the whole of it is asked.
    pub fn library_in_step_since(&self, before: &Model) -> bool {
        let crate::ids::Changed::Ids(changed) = self.changed_since(before) else { return self.library_in_step() };
        // Where the parts changed (a sync of what the command changed), each that differs must be a changed element's
        // part (a sketch line, a shape's point or split line), now its part or no longer one.
        let parts_same = self.library.parts == before.library.parts;
        let mut differing = if parts_same { Default::default() } else { self.library.parts.differing(&before.library.parts) };
        let (mut held, mut had) = (std::collections::BTreeSet::new(), Vec::new());
        let sketch =
            |m: &Model, id: Id| -> Vec<(&'static str, usize, Id, Guid)> { m.elements.get(id).map_or_else(Vec::new, element_parts) };
        let mut new = Vec::new();
        for &id in &changed {
            // An element that took another GUID; one made or taken away is asked of below, by its sketch and its GUID.
            let (now, was) = (self.elements.guid(id), before.elements.guid(id));
            if now.is_some() && was.is_some() && now != was {
                return self.library_in_step();
            }
            let (lines, before_lines) = (sketch(self, id), sketch(before, id));
            if lines != before_lines {
                // The library's parts as they were: the parts of its place aren't its lines.
                if parts_same {
                    return false;
                }
                let (Some(e), Some(g)) = (self.elements.get(id), now) else {
                    had.extend(before_lines.iter().map(|(.., l, _)| *l));
                    continue;
                };
                let owner = g.to_string();
                let of = format!("{} {owner}", e.category());
                for &(what, index, ref l, ref lg) in &lines {
                    let part = Part { what, of: of.clone(), owner: owner.clone(), index, guid: *lg };
                    let own = !crate::ids::unset(l)
                        && !lg.is_nil()
                        && lg.pending().is_none()
                        && self.library.part(*l) == Some(&part)
                        && self.library.get(*l).is_none()
                        && !self.elements.contains_key(*l)
                        && self.library.by_guid(*lg).is_none()
                        && !self.elements.contains_key(*lg)
                        && self.library.parts.by_guid(*lg) == Some(*l)
                        && !self.library.parts.is_shared(*lg);
                    if !own {
                        return false;
                    }
                    held.insert(*l);
                    differing.remove(l);
                }
                had.extend(before_lines.iter().map(|(.., l, _)| *l));
            }
            if let Some(g) = now {
                // A part's id taken by an element (an entry's is check_ids' to refuse, not out of step).
                if self.library.part(id).is_some() {
                    return false;
                }
                if was.is_none() {
                    new.push(g);
                }
            }
        }
        // What the changed elements held before and hold no more is no part now.
        for l in had {
            if !held.contains(&l) {
                if self.library.part(l).is_some() {
                    return false;
                }
                differing.remove(&l);
            }
        }
        differing.is_empty() && (new.is_empty() || !new.iter().any(|g| self.library.parts.by_guid(*g).is_some()))
    }

    pub fn library_in_step(&self) -> bool {
        let now = self.library_names();
        now.len() == self.library.len() && now.iter().all(|(k, n)| self.library.id(k, n).is_some()) && self.parts_in_step()
    }

    /// Each part of the library, with the id and GUID it holds, in order.
    pub fn parts_now(&self) -> Vec<(Id, Part)> {
        self.collect_parts(|_, _| {})
    }

    /// The end of each owner's contiguous run lets the sync compare its assigned identities before taking mutable access.
    fn collect_parts(&self, mut owner_end: impl FnMut(PartOwner, usize)) -> Vec<(Id, Part)> {
        fn add(out: &mut Vec<(Id, Part)>, what: &'static str, of: &str, owner: &str, parts: impl Iterator<Item = (Id, Guid)>) {
            out.extend(
                parts
                    .enumerate()
                    .map(|(index, (id, guid))| (id, Part { what, of: format!("{of} {owner}"), owner: owner.to_string(), index, guid })),
            );
        }
        let mut out = Vec::new();
        let t = &self.types;
        for (n, x) in &t.wall {
            add(&mut out, "layer", "wall type", n, x.layers.iter().map(|l| (l.id, l.guid)));
            owner_end(PartOwner::Wall, out.len());
        }
        for (n, x) in &t.floor {
            add(&mut out, "layer", "floor type", n, x.layers.iter().map(|l| (l.id, l.guid)));
            owner_end(PartOwner::Floor, out.len());
        }
        for (n, x) in &t.toposolid {
            add(&mut out, "layer", "toposolid type", n, x.layers.iter().map(|l| (l.id, l.guid)));
            owner_end(PartOwner::Toposolid, out.len());
        }
        for (n, x) in &t.roof {
            add(&mut out, "layer", "roof type", n, x.layers.iter().map(|l| (l.id, l.guid)));
            owner_end(PartOwner::Roof, out.len());
        }
        for (n, x) in &t.ceiling {
            add(&mut out, "layer", "ceiling type", n, x.layers.iter().map(|l| (l.id, l.guid)));
            owner_end(PartOwner::Ceiling, out.len());
        }
        for (n, x) in &t.soffit {
            add(&mut out, "layer", "soffit type", n, x.layers.iter().map(|l| (l.id, l.guid)));
            owner_end(PartOwner::Soffit, out.len());
        }
        for (n, f) in &self.families {
            add(&mut out, "form", "family", n, f.forms.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "sketch line", "family", n, f.sketch_lines().map(|l| (l.id, l.guid)));
            add(&mut out, "path leg", "family", n, f.forms.iter().flat_map(|x| x.legs()).map(|l| (l.id, l.guid)));
            add(&mut out, "symbol", "family", n, f.symbols.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "model line", "family", n, f.model_lines.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "web", "family", n, f.webs.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "connector", "family", n, f.connectors.iter().map(|x| (x.id, x.guid)));
            // A family's datums hold the GUIDs every family's do, and are no parts of the library.
            add(&mut out, "plane", "family", n, f.planes.iter().filter(|x| !x.datum()).map(|x| (x.id, x.guid)));
            add(&mut out, "line", "family", n, f.lines.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "dimension", "family", n, f.dimensions.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "nested family", "family", n, f.nested.iter().map(|x| (x.id, x.guid)));
            add(&mut out, "nested instance", "family", n, f.nested_instances.iter().map(|x| (x.id, x.guid)));
            owner_end(PartOwner::Family, out.len());
        }
        for (n, g) in &self.detail_groups {
            add(&mut out, "member", "detail group", n, g.members.iter().map(|x| (x.id, x.guid)));
            owner_end(PartOwner::DetailGroup, out.len());
        }
        for (n, g) in &self.model_groups {
            add(&mut out, "member", "model group", n, g.members.iter().map(|x| (x.id, x.guid)));
            owner_end(PartOwner::ModelGroup, out.len());
        }
        let revisions = self.revisions.iter().enumerate();
        out.extend(
            revisions.map(|(index, r)| {
                (r.id, Part { what: "revision", of: "the project".to_string(), owner: String::new(), index, guid: r.guid })
            }),
        );
        owner_end(PartOwner::Project, out.len());
        for tree in crate::browser::Tree::ALL {
            add(&mut out, "folder", "project browser", tree.key(), self.browser.folders(tree).into_iter().map(|x| (x.id, x.guid)));
        }
        owner_end(PartOwner::Browser, out.len());
        // An element's sketch lines, then a floor's or a roof's shape's points and split lines, the element named by its GUID,
        // which never changes.
        for (id, e) in self.elements.iter() {
            let parts = element_parts(e);
            if parts.is_empty() {
                continue;
            }
            let owner = self.guid(*id).to_string();
            let of = format!("{} {owner}", e.category());
            out.extend(
                parts.into_iter().map(|(what, index, id, guid)| (id, Part { what, of: of.clone(), owner: owner.clone(), index, guid })),
            );
            owner_end(PartOwner::Element(*id), out.len());
        }
        out
    }

    fn parts_in_step(&self) -> bool {
        let now = self.parts_now();
        let mut ids = std::collections::BTreeSet::new();
        let mut guids = std::collections::HashSet::new();
        now.len() == self.library.parts.len()
            && now.iter().all(|(id, p)| {
                !crate::ids::unset(id)
                    && !p.guid.is_nil()
                    && p.guid.pending().is_none()
                    && ids.insert(*id)
                    && guids.insert(p.guid)
                    && self.library.part(*id) == Some(p)
                    && self.library.get(*id).is_none()
                    && self.library.by_guid(p.guid).is_none()
                    && !self.elements.contains_key(*id)
                    && !self.elements.contains_key(p.guid)
            })
    }

    /// Each part given an id and a GUID where it has none, or has another's (a copy, a part brought in); then listed. Of
    /// two holding one, the one that held it before (at the same place in the same list) keeps it, else the first.
    fn sync_parts(&mut self, make: &mut dyn FnMut(&Model, Option<&Kind>, &str) -> Guid) {
        let mut owners = Vec::new();
        let mut start = 0;
        let now = self.collect_parts(|owner, end| {
            if end > start {
                owners.push((owner, start..end));
                start = end;
            }
        });
        let mut ids: std::collections::BTreeSet<Id> =
            self.elements.keys().copied().chain(self.library.entries().map(|(id, _)| id)).collect();
        let mut guids: std::collections::HashSet<Guid> =
            self.elements.with_guids().map(|(_, g, _)| g).chain(self.library.entries().map(|(_, e)| e.guid)).collect();
        let place = |p: &Part| (p.what, p.of.clone(), p.index);
        // Who keeps what: first, each that held its id and GUID before at the same place; then the first of the rest.
        let mut keep = vec![(false, false); now.len()];
        for (k, (id, p)) in now.iter().enumerate() {
            let before = self.library.part(*id).filter(|q| place(q) == place(p));
            if before.is_some() && !ids.contains(id) {
                ids.insert(*id);
                keep[k].0 = true;
            }
            if before.is_some_and(|q| q.guid == p.guid) && !guids.contains(&p.guid) {
                guids.insert(p.guid);
                keep[k].1 = true;
            }
        }
        for (k, (id, p)) in now.iter().enumerate() {
            if !keep[k].0 && !crate::ids::unset(id) && !ids.contains(id) {
                ids.insert(*id);
                keep[k].0 = true;
            }
            if !keep[k].1 && !p.guid.is_nil() && p.guid.pending().is_none() && !guids.contains(&p.guid) {
                guids.insert(p.guid);
                keep[k].1 = true;
            }
        }
        // New ones: ids down from the library's lowest, GUIDs made in order (a file read the same makes the same).
        let floor = self.elements.keys().next_back().map_or(crate::ids::FIRST_ID, |k| k + 1).max(self.next_id);
        // Below every entry's and every part's there has been, so a part taken away leaves its id unused.
        let mut below = self.library.lowest_id().unwrap_or(LAST_ID + 1);
        let given: Vec<(Id, Guid)> = now
            .iter()
            .zip(&keep)
            .map(|((id, p), (keep_id, keep_guid))| {
                let id = if *keep_id {
                    *id
                } else {
                    let mut next = below.saturating_sub(1);
                    while next >= floor && ids.contains(&next) {
                        next -= 1;
                    }
                    if next < floor {
                        next = ids.iter().next_back().map_or(crate::ids::FIRST_ID, |k| k + 1).max(floor);
                    } else {
                        below = next;
                    }
                    ids.insert(next);
                    next
                };
                let guid = if *keep_guid {
                    p.guid
                } else {
                    let mut g = make(self, None, &p.name());
                    while g.is_nil() || g.pending().is_some() || guids.contains(&g) {
                        g = Guid::new();
                    }
                    guids.insert(g);
                    g
                };
                (id, guid)
            })
            .collect();
        for (owner, range) in owners {
            let previous = &now[range.clone()];
            let assigned = &given[range];
            if previous.iter().map(|(id, p)| (*id, p.guid)).ne(assigned.iter().copied()) {
                let found = owner.assign(self, &previous[0].1.owner, assigned).is_some();
                debug_assert!(found, "the owner just enumerated must still exist");
            }
        }
        drop(now);
        drop(given);
        // Use the physical parts after assignment. A plane restored to a datum GUID leaves the registry,
        // and a part can change position or owner without receiving new numbers.
        let mut removed: std::collections::HashSet<Id> = self.library.parts.iter().map(|(id, _)| id).collect();
        for (id, part) in self.parts_now() {
            removed.remove(&id);
            if self.library.part(id) != Some(&part) {
                self.library.parts.insert(id, part);
            }
        }
        for id in removed {
            self.library.parts.remove(id);
        }
        self.library.lowest = self.library.lowest_id().unwrap_or(0);
    }

    /// [`Model::sync_library`] of a model a command made of `before`, which was in step, when the command changed elements
    /// and nothing else: the sketch lines of the elements it changed given ids and GUIDs as the whole sync gives them (new
    /// GUIDs as [`Model::sync_library_with`]'s `guid` makes them), and the parts of what it took away or redrew forgotten,
    /// without a walk through every element. False, having changed nothing, where more than elements changed: then the
    /// whole sync is the caller's to do.
    pub(crate) fn sync_since_with(&mut self, before: &Model, guid: &mut dyn FnMut(&Model, Option<&Kind>, &str) -> Guid) -> bool {
        let crate::ids::Changed::Ids(changed) = self.changed_since(before) else { return false };
        if self.library.parts != before.library.parts {
            return false;
        }
        if changed.iter().any(|&id| before.elements.contains_key(id) && self.elements.guid(id) != before.elements.guid(id)) {
            return false;
        }
        // The parts the changed elements held, and the parts they hold now (sketch lines, a shape's points and split lines), in
        // the order `parts_now` walks them.
        let old: Vec<Id> = changed
            .iter()
            .filter_map(|&id| before.elements.get(id))
            .flat_map(element_parts)
            .map(|(.., id, _)| id)
            .filter(|id| before.library.part(*id).is_some_and(|p| ELEMENT_PARTS.contains(&p.what)))
            .collect();
        struct Line {
            element: Id,
            id: Id,
            guid: Guid,
            part: Part,
        }
        let mut lines: Vec<Line> = Vec::new();
        for &element in &changed {
            let (Some(e), Some(g)) = (self.elements.get(element), self.elements.guid(element)) else { continue };
            let owner = g.to_string();
            let of = format!("{} {owner}", e.category());
            lines.extend(element_parts(e).into_iter().map(|(what, index, id, guid)| Line {
                element,
                id,
                guid,
                part: Part { what, of: of.clone(), owner: owner.clone(), index, guid },
            }));
        }
        if let Some(lowest) = lines.iter().map(|l| l.id).filter(|id| !crate::ids::unset(id)).min() {
            self.library.hold(lowest);
        }
        let prior = self.library.parts.clone();
        // Below every entry's and every part's there has been (those taken away now among them).
        let mut below = self.library.lowest_id().unwrap_or(LAST_ID + 1);
        for id in &old {
            self.library.parts.remove(*id);
        }
        let (mut claimed_ids, mut claimed_guids) = (std::collections::BTreeSet::new(), std::collections::HashSet::new());
        let id_taken = |m: &Model, claimed: &std::collections::BTreeSet<Id>, id: Id| {
            m.elements.contains_key(id) || m.library.get(id).is_some() || m.library.parts.contains_key(id) || claimed.contains(&id)
        };
        let guid_taken = |m: &Model, claimed: &std::collections::HashSet<Guid>, g: Guid| {
            m.elements.contains_key(g) || m.library.by_guid(g).is_some() || m.library.parts.by_guid(g).is_some() || claimed.contains(&g)
        };
        let place = |p: &Part| (p.what, p.of.clone(), p.index);
        // Who keeps what: first, each that held its id and GUID before at the same place; then the first of the rest.
        let mut keep = vec![(false, false); lines.len()];
        for (k, l) in lines.iter().enumerate() {
            let held = prior.get(l.id).filter(|q| place(q) == place(&l.part));
            if held.is_some() && !id_taken(self, &claimed_ids, l.id) {
                claimed_ids.insert(l.id);
                keep[k].0 = true;
            }
            if held.is_some_and(|q| q.guid == l.guid) && !guid_taken(self, &claimed_guids, l.guid) {
                claimed_guids.insert(l.guid);
                keep[k].1 = true;
            }
        }
        for (k, l) in lines.iter().enumerate() {
            if !keep[k].0 && !crate::ids::unset(&l.id) && !id_taken(self, &claimed_ids, l.id) {
                claimed_ids.insert(l.id);
                keep[k].0 = true;
            }
            if !keep[k].1 && !l.guid.is_nil() && l.guid.pending().is_none() && !guid_taken(self, &claimed_guids, l.guid) {
                claimed_guids.insert(l.guid);
                keep[k].1 = true;
            }
        }
        // New ones: ids down from the library's lowest, GUIDs made in order.
        let floor = self.elements.keys().next_back().map_or(crate::ids::FIRST_ID, |k| k + 1).max(self.next_id);
        for (k, l) in lines.iter_mut().enumerate() {
            if !keep[k].0 {
                let mut next = below.saturating_sub(1);
                while next >= floor && id_taken(self, &claimed_ids, next) {
                    next -= 1;
                }
                if next < floor {
                    let top = [
                        self.elements.keys().next_back().copied(),
                        self.library.entries().next_back().map(|(id, _)| id),
                        self.library.parts.last_id(),
                        claimed_ids.iter().next_back().copied(),
                    ];
                    next = top.into_iter().flatten().max().map_or(crate::ids::FIRST_ID, |k| k + 1).max(floor);
                } else {
                    below = next;
                }
                claimed_ids.insert(next);
                l.id = next;
            }
            if !keep[k].1 {
                let mut g = guid(self, None, &l.part.name());
                while g.is_nil() || g.pending().is_some() || guid_taken(self, &claimed_guids, g) {
                    g = Guid::new();
                }
                claimed_guids.insert(g);
                l.guid = g;
                l.part.guid = g;
            }
        }
        // Each element's lines given theirs, and the library its parts.
        let mut given = lines.iter().peekable();
        for &element in &changed {
            if given.peek().is_none_or(|l| l.element != element) {
                continue;
            }
            if let Some(e) = self.elements.get_mut(element) {
                element_parts_mut(e, &mut |id, guid| {
                    if let Some(l) = given.next_if(|l| l.element == element) {
                        (*id, *guid) = (l.id, l.guid);
                    }
                });
            }
        }
        for l in lines {
            self.library.parts.insert(l.id, l.part);
        }
        self.library.lowest = self.library.lowest_id().unwrap_or(0);
        true
    }

    /// [`Model::sync_since_with`], new GUIDs fresh.
    pub(crate) fn sync_since(&mut self, before: &Model) -> bool {
        self.sync_since_with(before, &mut |m: &Model, _: Option<&Kind>, _: &str| m.elements.fresh())
    }

    /// What the library has that has no id and GUID gets them; what it has no more loses them. A rename that kept its
    /// entry ([`Library::renamed`]) keeps them. Each part with none, or another's, gets its own.
    pub fn sync_library(&mut self) {
        self.sync_library_with(&mut |m: &Model, _: Option<&Kind>, _: &str| m.elements.fresh());
    }

    /// As [`Model::sync_library`], each new entry's GUID what `guid` makes of what it is and its name, and each new part's
    /// what it makes of none and the part's name (a GUID nothing has, or another is made).
    pub fn sync_library_with(&mut self, guid: &mut dyn FnMut(&Model, Option<&Kind>, &str) -> Guid) {
        if self.library_in_step() {
            return;
        }
        let now = self.library_names();
        let keep: std::collections::BTreeSet<&(Kind, String)> = now.iter().collect();
        let gone: Vec<Id> =
            self.library.entries().filter(|(_, e)| !keep.contains(&(e.kind.clone(), e.name.clone()))).map(|(id, _)| id).collect();
        // A type's values of project parameters go with it.
        let gone_guids: Vec<Guid> =
            gone.iter().filter_map(|id| self.library.entries().find(|(i, _)| i == id).map(|(_, e)| e.guid)).collect();
        for q in self.parameters.values_mut().filter(|q| !q.type_values.is_empty()) {
            q.type_values.retain(|g, _| !gone_guids.contains(g));
        }
        for id in gone {
            self.library.remove(id);
        }
        // Parts hold their ids themselves, and a file from before a new kind of entry has them right below its entries: the
        // new entries count down from below them too, so that none of the parts is given another id.
        if let Some(lowest) = self.parts_now().into_iter().map(|(id, _)| id).filter(|id| !crate::ids::unset(id)).min() {
            self.library.hold(lowest);
        }
        for (kind, name) in now {
            if self.library.id(&kind, &name).is_none() {
                let id = self.fresh_library_id();
                // A plant is known by the GUID it holds itself, which its name gave it and its links point at.
                let own = if kind == Kind::Plant { crate::plants::database::guid_named(self, &name) } else { None };
                let mut g = own.unwrap_or_else(|| guid(self, Some(&kind), &name));
                while self.library.by_guid(g).is_some() || self.elements.contains_key(g) || g.pending().is_some() {
                    g = self.elements.fresh();
                }
                let guid = g;
                let _ = self.library.insert(id, Entry { kind, name, guid });
            }
        }
        if !self.parts_in_step() {
            self.sync_parts(guid);
        }
    }

    /// Every part's id and GUID taken away, for [`Model::sync_library_with`] to give them anew.
    pub(crate) fn forget_parts(&mut self) {
        let t = &mut *self.types;
        let layers = t
            .wall
            .values_mut()
            .flat_map(|x| x.layers.iter_mut())
            .chain(t.floor.values_mut().flat_map(|x| x.layers.iter_mut()))
            .chain(t.roof.values_mut().flat_map(|x| x.layers.iter_mut()))
            .chain(t.ceiling.values_mut().flat_map(|x| x.layers.iter_mut()))
            .chain(t.toposolid.values_mut().flat_map(|x| x.layers.iter_mut()))
            .chain(t.soffit.values_mut().flat_map(|x| x.layers.iter_mut()));
        for l in layers {
            (l.id, l.guid) = (0, Guid::default());
        }
        for f in self.families.values_mut() {
            // A path's legs name forms and their lines by GUID.
            let named = f.forms.iter().any(crate::family::Form::routed);
            let kept = |g: Guid| if named { g } else { Guid::default() };
            f.forms.iter_mut().for_each(|x| (x.id, x.guid) = (0, kept(x.guid)));
            f.sketch_lines_mut().for_each(|l| (l.id, l.guid) = (0, kept(l.guid)));
            f.path_legs_mut().for_each(|l| (l.id, l.guid) = (0, kept(l.guid)));
            f.symbols.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            f.connectors.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            // Dimensions name model lines by GUID. Forms and lines also name their host planes and reference lines by GUID.
            f.model_lines.iter_mut().for_each(|x| x.id = 0);
            f.webs.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            f.planes.iter_mut().filter(|x| !x.datum()).for_each(|x| x.id = 0);
            f.lines.iter_mut().for_each(|x| x.id = 0);
            f.dimensions.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            f.nested.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            f.nested_instances.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
        }
        for g in self.detail_groups.values_mut().chain(self.model_groups.values_mut()) {
            g.members.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
        }
        // Clouds and sheets name revisions by GUID, so those stay.
        self.revisions.iter_mut().for_each(|x| x.id = 0);
        self.browser.folders_mut(&mut |x| (x.id, x.guid) = (0, Guid::default()));
        for e in self.elements.values_mut() {
            if let crate::model::Element::Wall(w) = e {
                if let Some(c) = &mut w.curtain {
                    c.parts.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                    c.grids.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                }
                w.framing_edits.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                w.sweeps.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                w.reveals.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            }
            if let crate::model::Element::Roof(r) = e {
                r.fascias.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                r.gutters.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            }
            if let crate::model::Element::Railing(rl) = e {
                rl.parts.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                rl.junctions.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            }
            if let Some(edits) = floor_or_roof_edits(e) {
                edits.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            }
            if let crate::model::Element::Toposolid(t) = e {
                t.labels.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            }
            if let Some(lines) = e.sketch_mut() {
                lines.iter_mut().for_each(|l| (l.id, l.guid) = (0, Guid::default()));
            }
            if let Some(sh) = e.shape_mut() {
                sh.points.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
                sh.lines.iter_mut().for_each(|x| (x.id, x.guid) = (0, Guid::default()));
            }
        }
        self.library.parts = Parts::default();
    }

    /// The next id for the library, which counts down from [`LAST_ID`] while elements count up from
    /// [`FIRST_ID`](crate::ids::FIRST_ID): one id space, a new project's library not in its elements' way. Should the two
    /// meet, the library goes on past the elements.
    pub fn fresh_library_id(&mut self) -> Id {
        let below = self.library.lowest_id().map_or(LAST_ID, |f| f.saturating_sub(1));
        let floor = self.elements.keys().next_back().map_or(crate::ids::FIRST_ID, |k| k + 1).max(self.next_id);
        let mut id = below;
        while id >= floor && (self.elements.contains_key(id) || self.library.taken(id)) {
            id -= 1;
        }
        if id < floor {
            return self.fresh_id();
        }
        id
    }

    /// What `text` names among `kind`: its name, or its GUID.
    pub fn library_name(&self, kind: &Kind, text: &str) -> Option<String> {
        if self.library.id(kind, text).is_some() {
            return Some(text.to_string());
        }
        let (_, e) = self.library.by_guid(Guid::parse(text)?)?;
        (e.kind == *kind).then(|| e.name.clone())
    }
}

/// Each name `g` holds of a library entry, given to `f` with what it names, which may put another in its place: a view's
/// template, filters, phase, phase filter, design options, its linework's line styles and the CAD drawings whose layers it hides.
pub(crate) fn graphics_refs(g: &mut crate::graphics::Graphics, f: &mut dyn FnMut(&Kind, &mut String)) {
    for o in g.categories.values_mut().chain(g.elements.values_mut()).chain(g.filters.iter_mut().map(|a| &mut a.over)) {
        for name in o.patterns_mut() {
            f(&Kind::FillPattern, name);
        }
    }
    if let Some(t) = &mut g.template {
        f(&Kind::ViewTemplate, t);
    }
    for a in &mut g.filters {
        f(&Kind::ViewFilter, &mut a.filter);
    }
    if let Some(p) = &mut g.phase {
        f(&Kind::Phase, p);
    }
    if let Some(p) = &mut g.phase_filter {
        f(&Kind::PhaseFilter, p);
    }
    for name in g.tag_new.values_mut().flatten() {
        f(&Kind::TagType, name);
    }
    for l in &mut g.linework {
        if let Some(s) = &mut l.style {
            f(&Kind::LineStyle, s);
        }
    }
    options_refs(&mut g.options, f);
    g.layers = std::mem::take(&mut g.layers)
        .into_iter()
        .map(|(mut cad, layers)| {
            f(&Kind::Cad, &mut cad);
            (cad, layers)
        })
        .collect();
}

/// A component's (or a family door's) family and its type of it, each given to `f`: the type as `family: type`, or as the
/// GUID it is in a file. The family is given first when it is a GUID (a file read: its name, then the type's), else last
/// (its name, while the type is looked up by it).
pub(crate) fn family_and_type(family: &mut String, type_name: &mut String, f: &mut dyn FnMut(&Kind, &mut String)) {
    let is_guid = |t: &str| Guid::parse(t).is_some_and(|g| g.pending().is_none());
    if is_guid(family) {
        f(&Kind::Family, family);
    }
    let was = format!("{family}: ");
    let mut full = if is_guid(type_name) { type_name.clone() } else { format!("{was}{type_name}") };
    f(&Kind::FamilyType, &mut full);
    if !is_guid(family) {
        f(&Kind::Family, family);
    }
    // `family: type` back to the type, under the family's name as it is now; a GUID stays one.
    *type_name = match full.strip_prefix(&format!("{family}: ")) {
        Some(t) => t.to_string(),
        None if is_guid(&full) => full,
        // The family alone renamed, whatever its own name holds.
        None if full.starts_with(&was) => full.split_off(was.len()),
        // Renamed with its family (Insert from File): the type's part, after the family's old name.
        None => full.split_once(": ").map_or(full.clone(), |(_, t)| t.to_string()),
    };
}

/// Option `option` of set `set`, given to `f` by its full name (`set: option`), or as the GUID it is in a file; what `f`
/// makes of it, as the option's own name, or the GUID it is in a file.
pub(crate) fn option_ref(set: &str, option: &str, f: &mut dyn FnMut(&Kind, &mut String)) -> String {
    let mut full = if Guid::parse(option).is_some_and(|g| g.pending().is_none()) { option.to_string() } else { format!("{set}: {option}") };
    f(&Kind::DesignOption, &mut full);
    full.rsplit_once(": ").map_or(full.clone(), |(_, o)| o.to_string())
}

/// The fields, and the phases and design options compared, a schedule's or a view filter's rules name.
pub(crate) fn rules_refs(fields: &mut [&mut String], rules: &mut [crate::schedule::Filter], f: &mut dyn FnMut(&Kind, &mut String)) {
    // A field of what an element belongs to (`Host: Fire Rating`) names the parameter after its source.
    let named = |name: &mut String, f: &mut dyn FnMut(&Kind, &mut String)| {
        let Some((source, field)) = crate::schedule::belongs::split(name) else { return f(&Kind::Parameter, name) };
        let mut field = field.to_string();
        f(&Kind::Parameter, &mut field);
        *name = format!("{}: {field}", source.label());
    };
    for name in fields.iter_mut() {
        named(name, f);
    }
    for r in rules {
        let kind = match r.field.as_str() {
            crate::phasing::CREATED | crate::phasing::DEMOLISHED => Some(Kind::Phase),
            crate::phasing::OPTION => Some(Kind::DesignOption),
            _ => None,
        };
        named(&mut r.field, f);
        if let Some(to) = &mut r.to {
            named(to, f);
        }
        if let (Some(kind), serde_json::Value::String(v)) = (kind, &mut r.value) {
            f(&kind, v);
        }
    }
}

/// The text types and rule line styles a schedule's appearance names, given to `f`.
pub(crate) fn appearance_refs(a: &mut crate::schedule::Appearance, f: &mut dyn FnMut(&Kind, &mut String)) {
    for zone in [&mut a.title, &mut a.heading, &mut a.cell, &mut a.total] {
        if let Some(t) = &mut zone.text_type {
            f(&Kind::TextType, t);
        }
    }
    for rule in [&mut a.rules.frame, &mut a.rules.title, &mut a.rules.header, &mut a.rules.rows, &mut a.rules.columns, &mut a.rules.totals]
    {
        if let Some(s) = &mut rule.line_style {
            f(&Kind::LineStyle, s);
        }
    }
}

/// The text types and border line styles a named schedule style's field formatting names, given to `f`.
fn style_field_refs(x: &mut crate::schedule::FieldStyle, f: &mut dyn FnMut(&Kind, &mut String)) {
    for t in [&mut x.text_type, &mut x.heading_text_type, &mut x.cell_text_type].into_iter().flatten() {
        f(&Kind::TextType, t);
    }
    for s in [&mut x.border_line_style, &mut x.heading_border_line_style, &mut x.cell_border_line_style].into_iter().flatten() {
        f(&Kind::LineStyle, s);
    }
}

/// The text types and line styles a named schedule style's appearance and fields name, given to `f`.
pub(crate) fn schedule_style_refs(style: &mut crate::schedule::ScheduleStyle, f: &mut dyn FnMut(&Kind, &mut String)) {
    appearance_refs(&mut style.appearance, f);
    for x in style.fields.values_mut() {
        style_field_refs(x, f);
    }
}

/// Each design option chosen, by set, and its set, given to `f`.
fn options_refs(options: &mut std::collections::BTreeMap<String, String>, f: &mut dyn FnMut(&Kind, &mut String)) {
    *options = std::mem::take(options)
        .into_iter()
        .map(|(mut set, option)| {
            let option = option_ref(&set, &option, f);
            f(&Kind::OptionSet, &mut set);
            (set, option)
        })
        .collect();
}

/// The text types, line styles, parameter fields and rule values a schedule names, given to `f`.
fn schedule_refs(sc: &mut crate::model::Schedule, f: &mut dyn FnMut(&Kind, &mut String)) {
    if let Some(t) = &mut sc.text_type {
        f(&Kind::TextType, t);
    }
    if let Some(s) = &mut sc.border_line_style {
        f(&Kind::LineStyle, s);
    }
    appearance_refs(&mut sc.appearance, f);
    for x in &mut sc.fields {
        for t in [&mut x.text_type, &mut x.heading_text_type, &mut x.cell_text_type].into_iter().flatten() {
            f(&Kind::TextType, t);
        }
        for s in [&mut x.border_line_style, &mut x.heading_border_line_style, &mut x.cell_border_line_style].into_iter().flatten() {
            f(&Kind::LineStyle, s);
        }
    }
    let mut fields: Vec<&mut String> = sc
        .fields
        .iter_mut()
        .map(|x| &mut x.name)
        .chain(sc.sort.iter_mut().map(|x| &mut x.field))
        .chain(sc.checks.iter_mut().map(|x| &mut x.field))
        .collect();
    rules_refs(&mut fields, &mut sc.filters, f);
    if let Some(g) = &mut sc.graphic {
        g.names_mut(f);
    }
    if let Some(p) = &mut sc.phase {
        f(&Kind::Phase, p);
    }
    if let Some(p) = &mut sc.phase_filter {
        f(&Kind::PhaseFilter, p);
    }
    options_refs(&mut sc.options, f);
    for o in &mut sc.overrides {
        if let Some(t) = &mut o.text_type {
            f(&Kind::TextType, t);
        }
        if let Some(b) = &mut o.border {
            f(&Kind::LineStyle, b);
        }
    }
    for l in &mut sc.title_lines {
        if let Some(t) = &mut l.text_type {
            f(&Kind::TextType, t);
        }
    }
    let mut named: Vec<&mut String> = sc.overrides.iter_mut().filter_map(|o| o.field.as_mut()).collect();
    named.extend(sc.conditional.iter_mut().flat_map(|c| std::iter::once(&mut c.field).chain(&mut c.to)));
    rules_refs(&mut named, &mut [], f);
    if let Some(e) = &mut sc.embed {
        let mut names: Vec<&mut String> = e.fields.iter_mut().map(|x| &mut x.name).chain(e.sort.iter_mut().map(|x| &mut x.field)).collect();
        rules_refs(&mut names, &mut e.filters, f);
    }
    // A schedule of areas keeps to its set, and to the types it lists, by name.
    if sc.category() == "area" {
        for x in &mut sc.filters {
            if let (field @ ("Area Set" | "Type"), serde_json::Value::String(n)) = (x.field.as_str(), &mut x.value) {
                f(if field == "Type" { &Kind::AreaType } else { &Kind::AreaSet }, n);
            }
        }
    }
}

impl crate::model::Element {
    /// Each name it holds of a library entry, given to `f` with what it names, which may put another in its place: its
    /// type, its family, the phases, the design option and the materials painted its `params` hold, a view's template,
    /// filters, phases and options, a schedule's parameter fields, its text types, line styles and the phases its filters
    /// compare, and the materials its imported shape is drawn in. (A family's types
    /// are its own: a component's or a family door's type is the family's.)
    pub fn lib_refs_mut(&mut self, f: &mut dyn FnMut(&Kind, &mut String)) {
        self.names_mut(&mut |_, k, n| f(k, n));
    }

    /// [`Element::lib_refs_mut`](crate::model::Element::lib_refs_mut) with each name's place, which says how a file holds it. (Its
    /// values of its family's material parameters need the family: the model's walk adds them.)
    pub(crate) fn names_mut(&mut self, sink: &mut crate::names::Sink) {
        use crate::model::{Element, run_arm};
        use crate::names::{Slot, material};
        // Names a file holds as they are.
        match self {
            Element::Toposolid(x) => {
                let along = x.path.iter_mut().flat_map(|p| [&mut p.curbs.left, &mut p.curbs.right]).flatten();
                along.chain(x.curbs.iter_mut().map(|e| &mut e.curb)).for_each(|c| c.names_mut(sink));
            }
            Element::Toposurface(x) => material(&mut x.material, Slot::by_name("material"), sink),
            Element::FramingSystem(x) => x.rule.names_mut(sink),
            // Hardscape types are floor types.
            Element::Floor(x) if x.hardscape.is_some() => sink(Slot::by_name("type"), &Kind::Type("floor".into()), &mut x.type_name),
            _ => {}
        }
        // What a floor is made of from a phase on. (The phase itself is renamed with the phases: `phasing.rs`.)
        if let Element::Floor(x) = self {
            for c in &mut x.compositions {
                c.names_mut(sink);
            }
        }
        // What a structural column or a beam is finished with from a phase on, likewise
        // (and a snapshot a file holds on anything else, so its names are not lost either).
        if let Some(x) = self.column_mut() {
            for c in &mut x.compositions {
                c.names_mut(sink);
            }
        }
        if let Some(x) = self.run_mut() {
            for c in &mut x.compositions {
                c.names_mut(sink);
            }
        }
        if let Element::Ceiling(x) = self {
            for c in &mut x.compositions {
                c.names_mut(sink);
            }
        }
        // What a wall is made of from a phase on, and what a region of a floor, a ceiling
        // or a wall is made of in its phase, likewise.
        if let Element::Wall(x) = self {
            for c in &mut x.compositions {
                crate::names::layers(&mut c.layers, crate::names::Written::Name, sink);
            }
        }
        let outlines = match self {
            Element::Floor(x) => Some(&mut x.outlines),
            Element::Ceiling(x) => Some(&mut x.outlines),
            Element::Wall(x) => Some(&mut x.outlines),
            _ => None,
        };
        if let Some(outlines) = outlines {
            for c in outlines {
                c.names_mut(sink);
            }
        }
        let f: &mut dyn FnMut(&Kind, &mut String) = &mut |k, n| sink(Slot::PLAIN, k, n);
        let category = self.category().to_string();
        // The materials its imported shape is drawn in.
        for p in self.imported_mut().into_iter().flatten().flat_map(|s| s.parts.iter_mut()).filter(|p| !p.material.is_empty()) {
            f(&Kind::Material, &mut p.material);
        }
        match self {
            Element::Wall(w) => {
                f(&Kind::Type(category), &mut w.type_name);
                if let Some(c) = &mut w.curtain {
                    c.names_mut(f);
                }
                for r in &mut w.reveals {
                    family_and_type(&mut r.profile, &mut r.type_name, f);
                }
                for sw in &mut w.sweeps {
                    family_and_type(&mut sw.profile, &mut sw.type_name, f);
                    if !sw.material.is_empty() {
                        f(&Kind::Material, &mut sw.material);
                    }
                }
            }
            // (A hardscape's type is given above.)
            Element::Floor(x) => {
                if x.hardscape.is_none() {
                    f(&Kind::Type(category), &mut x.type_name);
                }
                if let Some(framing) = &mut x.framing {
                    f(&Kind::Type("framing".into()), framing);
                }
            }
            Element::Ceiling(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::Roof(x) => {
                f(&Kind::Type(category), &mut x.type_name);
                if let Some(framing) = &mut x.framing {
                    f(&Kind::Type("framing".into()), framing);
                }
                for fa in &mut x.fascias {
                    f(&Kind::Type("fascia".into()), &mut fa.type_name);
                }
                for g in &mut x.gutters {
                    f(&Kind::Type("gutter".into()), &mut g.type_name);
                }
            }
            Element::Toposolid(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::Soffit(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::Downspout(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::Truss(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::Railing(x) => {
                f(&Kind::Type(category), &mut x.type_name);
                for material in x.parts.iter_mut().filter_map(|p| p.material.as_mut()).filter(|m| !m.is_empty()) {
                    f(&Kind::Material, material);
                }
            }
            Element::Room(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::UnplacedRoom(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::Area(x) => f(&Kind::AreaType, &mut x.type_name),
            Element::AreaLine(x) => f(&Kind::AreaSet, &mut x.set),
            Element::PlanView(v) => {
                if let Some(set) = &mut v.area_set {
                    f(&Kind::AreaSet, set);
                }
            }
            // A stair of no type names none.
            Element::Stair(x) if !x.type_name.is_empty() => f(&Kind::Type(category), &mut x.type_name),
            Element::Ramp(x) if !x.type_name.is_empty() => f(&Kind::Type(category), &mut x.type_name),
            Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => f(&Kind::Type(category), &mut c.type_name),
            run_arm!(r) => f(&Kind::Type(category), &mut r.type_name),
            Element::Door(o) | Element::Window(o) => match &mut o.family {
                Some(family) => family_and_type(family, &mut o.type_name, f),
                None => f(&Kind::Type(category), &mut o.type_name),
            },
            Element::Circuit(c) => {
                for v in c.voltages_mut() {
                    f(&Kind::Voltage, v);
                }
                if let Some(w) = &mut c.wires {
                    for t in w.wire_types_mut() {
                        f(&Kind::WireType, t);
                    }
                }
            }
            Element::Component(c) => {
                family_and_type(&mut c.family, &mut c.type_name, f);
                for p in &mut c.face_paint {
                    f(&Kind::Material, &mut p.material);
                }
                if let Some(d) = c.panel.as_mut().and_then(|p| p.distribution.as_mut()) {
                    f(&Kind::DistributionSystem, d);
                }
            }
            Element::Annotation(a) => family_and_type(&mut a.family, &mut a.type_name, f),
            Element::Hedge(h) => family_and_type(&mut h.family, &mut h.type_name, f),
            Element::Creeper(x) => f(&Kind::Type(category), &mut x.type_name),
            Element::PlantingArea(a) => {
                for s in &mut a.mix {
                    family_and_type(&mut s.family, &mut s.type_name, f);
                }
            }
            Element::PointCloud(pc) => f(&Kind::Cloud, &mut pc.cloud),
            Element::FramingSystem(sys) if !sys.type_name.is_empty() => f(&Kind::Type("framingsystem".into()), &mut sys.type_name),
            // A framing member's material is the library's, as a run's type's is.
            Element::FramingMember(mb) if !mb.material.trim().is_empty() => f(&Kind::Material, &mut mb.material),
            Element::Tag(t) => {
                if let Some(label) = &mut t.label {
                    f(&Kind::Parameter, label);
                }
                if let Some(name) = &mut t.type_name {
                    f(&Kind::TagType, name);
                }
            }
            Element::DetailLine(l) => f(&Kind::LineStyle, &mut l.style),
            Element::DetailGroup(g) => f(&Kind::DetailGroup, &mut g.type_name),
            Element::ModelGroup(g) => f(&Kind::ModelGroup, &mut g.type_name),
            Element::Array(a) if a.host.is_some() => {}
            Element::Array(a) => f(if a.detail { &Kind::DetailGroup } else { &Kind::ModelGroup }, &mut a.group_type),
            Element::RepeatingDetail(r) => f(&Kind::DetailGroup, &mut r.type_name),
            Element::FilledRegion(r) => {
                f(&Kind::FilledRegionType, &mut r.type_name);
                if let Some(st) = &mut r.line_style {
                    f(&Kind::LineStyle, st);
                }
                for st in r.sketch.iter_mut().filter_map(|l| l.style.as_mut()) {
                    f(&Kind::LineStyle, st);
                }
            }
            Element::CadImport(ci) => f(&Kind::Cad, &mut ci.cad),
            Element::Image(im) => f(&Kind::Picture, &mut im.picture),
            Element::View3D(v) => {
                if let crate::view3d::background::Fill::Image { picture, .. } = &mut v.background.fill {
                    f(&Kind::Picture, picture);
                }
            }
            Element::Text(n) => f(&Kind::TextType, &mut n.type_name),
            Element::Viewport(v) => f(&Kind::ViewportType, &mut v.type_name),
            Element::Dimension(d) => f(&Kind::DimensionType, &mut d.type_name),
            Element::Dimension3D(d) => f(&Kind::DimensionType, &mut d.type_name),
            Element::Grid(g) => f(&Kind::GridType, &mut g.type_name),
            Element::Section(v) => {
                if let Some(t) = &mut v.type_name {
                    f(&Kind::SectionType, t);
                }
            }
            Element::Elevation(v) => {
                if let Some(t) = &mut v.type_name {
                    f(&Kind::ElevationType, t);
                }
            }
            // A sheet of no type (a file of 22 before it is given one) names none.
            Element::Sheet(sh) if !sh.type_name.is_empty() => f(&Kind::Type(category), &mut sh.type_name),
            Element::Spot(sp) => {
                if let Some(t) = &mut sp.type_name {
                    f(if sp.coordinate { &Kind::SpotCoordinateType } else { &Kind::SpotElevationType }, t);
                }
            }
            Element::Level(l) => {
                if let Some(t) = &mut l.type_name {
                    f(&Kind::LevelType, t);
                }
            }
            Element::Schedule(sc) => schedule_refs(sc, f),
            Element::Part(p) => {
                if let Some(material) = &mut p.material {
                    f(&Kind::Material, material);
                }
            }
            Element::GraphicLegend(g) => g.names_mut(f),
            // A stair, a ramp, a system or a sheet of no type, and what names nothing but what follows. No `_`: a new kind of
            // element says here whether it does. (A nested instance's names follow its host's, and a legend may list types the
            // project no longer has.)
            Element::Stair(_)
            | Element::Ramp(_)
            | Element::FramingSystem(_)
            | Element::FramingMember(_)
            | Element::Sheet(_)
            | Element::RefPlane(_)
            | Element::Shaft(_)
            | Element::Mass(_)
            | Element::RoomSeparator(_)
            | Element::PropertyLine(_)
            | Element::Rebar(_)
            | Element::Nested(_)
            | Element::Table(_)
            | Element::Toposurface(_)
            | Element::NorthArrow(_)
            | Element::ColumnSchedule(_)
            | Element::DetailView(_)
            | Element::DraftingView(_)
            | Element::Link(_)
            | Element::PanelSchedule(_)
            | Element::RebarDetail(_)
            | Element::ProjectInfo(_)
            | Element::RevisionCloud(_)
            | Element::ScopeBox(_)
            | Element::DormerCut(_) => {}
        }
        if let Some(g) = crate::graphics::graphics_mut(self) {
            graphics_refs(g, f);
        }
        if let Some(params) = self.params_mut() {
            for (key, kind) in [
                (crate::phasing::CREATED, Kind::Phase),
                (crate::phasing::DEMOLISHED, Kind::Phase),
                (crate::phasing::OPTION, Kind::DesignOption),
            ] {
                if let Some(serde_json::Value::String(v)) = params.get_mut(key) {
                    f(&kind, v);
                }
            }
            if let Some(serde_json::Value::Object(paint)) = params.get_mut(crate::paint::KEY) {
                for v in paint.values_mut() {
                    if let serde_json::Value::String(m) = v {
                        f(&Kind::Material, m);
                    }
                }
            }
            for id in params.values_mut().filter_map(crate::photos::id_mut) {
                f(&Kind::Picture, id);
            }
        }
    }
}

/// Each key of `map` is a name of a library entry of `kind`: each is given to `f`, which may put another in its place.
pub(crate) fn rekey_names<T>(map: &mut BTreeMap<String, T>, kind: &Kind, f: &mut dyn FnMut(&Kind, &mut String)) {
    let keys: Vec<String> = map.keys().cloned().collect();
    let mut moved = Vec::new();
    for key in keys {
        let mut name = key.clone();
        f(kind, &mut name);
        if name != key
            && let Some(value) = map.remove(&key)
        {
            moved.push((name, value));
        }
    }
    for (name, value) in moved {
        map.insert(name, value);
    }
}

impl Model {
    /// Each component's and family door's or window's values of its family's instance parameters, keyed by what `key`
    /// makes of `family: parameter` (a GUID in a file); a material parameter's value, by what `material` makes of it.
    fn rekey_family_params(&mut self, key: &dyn Fn(&str, &str) -> Option<String>, reference: &dyn Fn(&Kind, &str) -> Option<String>) {
        let families = &self.families;
        let members = self
            .model_groups
            .values_mut()
            .chain(self.detail_groups.values_mut())
            .flat_map(|t| t.members.iter_mut().map(|m| &mut m.element));
        for e in self.elements.values_mut().chain(members) {
            let Some((family, _)) = e.family() else { continue };
            let Some(fam) = families.get(family) else { continue };
            let family = family.to_string();
            let Some(params) = e.params_mut() else { continue };
            let names: Vec<String> = params.keys().cloned().collect();
            for n in names {
                let Some(k) = key(&family, &n) else { continue };
                let Some(mut v) = params.remove(&n) else { continue };
                // The parameter, by its name: the one given, or the one the key is.
                let named = fam.parameters.iter().find(|p| p.name == n || p.name == k);
                if let (Some(p), Value::String(m)) = (named, &mut v)
                    && let Some(kind) = match p.kind {
                        crate::family::Kind::Material => Some(Kind::Material),
                        crate::family::Kind::Image => Some(Kind::Picture),
                        _ => None,
                    }
                    && let Some(to) = reference(&kind, m)
                {
                    *m = to;
                }
                params.insert(k, v);
            }
        }
    }

    /// Each element's values of project parameters, keyed by what `key` makes of each parameter's name.
    fn rekey_params(&mut self, key: &dyn Fn(&str) -> Option<String>) {
        for params in self.elements.values_mut().filter_map(crate::model::Element::params_mut) {
            let names: Vec<String> = params.keys().filter(|k| key(k).is_some()).cloned().collect();
            for n in names {
                if let (Some(v), Some(k)) = (params.remove(&n), key(&n)) {
                    params.insert(k, v);
                }
            }
        }
    }

    /// The project as a file holds it: every name of a library entry its GUID (but the few [`crate::names::Written`] says a
    /// file holds as they are), and the values of project parameters keyed by theirs.
    pub fn to_json(&self) -> Result<String, String> {
        self.to_json_as(false)
    }

    /// [`Model::to_json`] with the shared nested instances' elements written too, by the ids and GUIDs they have here: what a
    /// Co-Work host sends a guest whole, so the guest's copy gives them the host's ids rather than ids of its own.
    pub fn to_json_with_derived(&self) -> Result<String, String> {
        self.to_json_as(true)
    }

    fn to_json_as(&self, derived: bool) -> Result<String, String> {
        let mut m = self.clone();
        m.sync_library();
        let lib = m.library.clone();
        // While the families have their names: their instance parameters' values, by the parameters' GUIDs.
        m.rekey_family_params(
            &|family, n| lib.guid(&Kind::FamilyParameter, &format!("{family}: {n}")).map(|g| g.to_string()),
            &|kind, name| lib.guid(kind, name).map(|g| g.to_string()),
        );
        // While the tables have theirs: what each pick says, by its row's.
        m.rekey_picks(&|table, key| lib.guid(&Kind::KeyRow, &format!("{table}: {key}")).map(|g| g.to_string()));
        m.names_mut(&mut |_, slot, kind, name| {
            if slot.written == crate::names::Written::Guid
                && let Some(g) = lib.guid(kind, name)
            {
                *name = g.to_string();
            }
        });
        m.rekey_params(&|n| lib.guid(&Kind::Parameter, n).map(|g| g.to_string()));
        // Compact, its elements written on every core (`bimc::json`): pretty JSON made a file a third bigger, and slower to read.
        let elements = std::mem::take(&mut m.elements);
        crate::bimc::json(&m, &elements, derived)
    }

    /// What a file's GUIDs name, named again, and what has no id and GUID given them: what [`Model::to_json`] did, undone.
    pub(crate) fn names_from_file(&mut self) {
        let lib = self.library.clone();
        let name = |kind: &Kind, text: &str| {
            let (_, e) = lib.by_guid(Guid::parse(text).filter(|g| g.pending().is_none())?)?;
            (e.kind == *kind).then(|| e.name.clone())
        };
        self.lib_refs_mut(&mut |kind, text| {
            if let Some(n) = name(kind, text) {
                *text = n;
            }
        });
        self.rekey_params(&|k| name(&Kind::Parameter, k));
        self.rekey_family_params(
            &|family, k| name(&Kind::FamilyParameter, k).and_then(|n| n.strip_prefix(&format!("{family}: ")).map(String::from)),
            &name,
        );
        self.rekey_picks(&|table, k| name(&Kind::KeyRow, k).and_then(|n| n.strip_prefix(&format!("{table}: ")).map(String::from)));
        self.sync_library();
        crate::classification::keynote_links::identify(self);
    }
}

/// A named definition or a project element whose parts occupy one run in `parts_now`.
enum PartOwner {
    Wall,
    Floor,
    Toposolid,
    Roof,
    Ceiling,
    Soffit,
    Family,
    DetailGroup,
    ModelGroup,
    Project,
    Browser,
    Element(Id),
}

impl PartOwner {
    fn assign(self, m: &mut Model, name: &str, assigned: &[(Id, Guid)]) -> Option<()> {
        let mut index = 0;
        let mut give = |id: &mut Id, guid: &mut Guid| {
            if let Some(&identity) = assigned.get(index) {
                (*id, *guid) = identity;
            }
            index += 1;
        };
        let mut layers = |layers: &mut [crate::model::Layer]| {
            layers.iter_mut().for_each(|l| give(&mut l.id, &mut l.guid));
        };
        match self {
            Self::Wall => layers(&mut m.types.wall.get_mut(name)?.layers),
            Self::Floor => layers(&mut m.types.floor.get_mut(name)?.layers),
            Self::Toposolid => layers(&mut m.types.toposolid.get_mut(name)?.layers),
            Self::Roof => layers(&mut m.types.roof.get_mut(name)?.layers),
            Self::Ceiling => layers(&mut m.types.ceiling.get_mut(name)?.layers),
            Self::Soffit => layers(&mut m.types.soffit.get_mut(name)?.layers),
            Self::Family => assign_family_parts(m.families.get_mut(name)?, &mut give),
            Self::DetailGroup | Self::ModelGroup => {
                let groups = if matches!(self, Self::DetailGroup) { &mut m.detail_groups } else { &mut m.model_groups };
                for member in &mut groups.get_mut(name)?.members {
                    give(&mut member.id, &mut member.guid);
                }
            }
            Self::Project => m.revisions.iter_mut().for_each(|r| give(&mut r.id, &mut r.guid)),
            Self::Browser => m.browser.folders_mut(&mut |x| give(&mut x.id, &mut x.guid)),
            Self::Element(id) => element_parts_mut(m.elements.get_mut(id)?, &mut give),
        }
        debug_assert_eq!(index, assigned.len());
        Some(())
    }
}

impl crate::family::Family {
    /// Give a copy of the definition stable part identities for comparison across libraries.
    /// Use the same remapping as a library copy so cuts, paint and dimensions still refer to the right parts.
    pub(crate) fn canonicalize_part_ids(&mut self) {
        let mut next = 0;
        assign_family_parts(self, &mut |id, guid| {
            next += 1;
            *id = 0;
            *guid = Guid::seeded(0, next);
        });
        for child in &mut self.nested {
            child.family.canonicalize_part_ids();
        }
    }
}

fn assign_family_parts(f: &mut crate::family::Family, give: &mut dyn FnMut(&mut Id, &mut Guid)) {
    let forms_were: Vec<Guid> = f.forms.iter().map(|x| x.guid).collect();
    let instances_were: Vec<Guid> = f.nested_instances.iter().map(|x| x.guid).collect();
    let symbols_were: Vec<Guid> = f.symbols.iter().map(|x| x.guid).collect();
    // A path's legs name faces as its lines do.
    let along = |f: &crate::family::Family| -> Vec<Guid> {
        f.sketch_lines().map(|l| l.guid).chain(f.forms.iter().flat_map(|x| x.legs()).map(|l| l.guid)).collect()
    };
    let lines_were = along(f);
    f.forms.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    f.sketch_lines_mut().for_each(|l| give(&mut l.id, &mut l.guid));
    f.path_legs_mut().for_each(|l| give(&mut l.id, &mut l.guid));
    f.symbols.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    let model_lines_were: Vec<Guid> = f.model_lines.iter().map(|l| l.guid).collect();
    f.model_lines.iter_mut().for_each(|l| give(&mut l.id, &mut l.guid));
    f.webs.iter_mut().for_each(|w| give(&mut w.id, &mut w.guid));
    f.connectors.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    // A plane or a line given another GUID (a copy's) takes what is drawn on it along.
    let was: (Vec<Guid>, Vec<Guid>) = (f.planes.iter().map(|x| x.guid).collect(), f.lines.iter().map(|x| x.guid).collect());
    f.planes.iter_mut().filter(|x| !x.datum()).for_each(|x| give(&mut x.id, &mut x.guid));
    f.lines.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    f.dimensions.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    f.nested.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    f.nested_instances.iter_mut().for_each(|x| give(&mut x.id, &mut x.guid));
    let moved = |old: &[Guid], new: Vec<Guid>| -> Vec<(Guid, Guid)> {
        old.iter().zip(new).filter(|(a, b)| !a.is_nil() && **a != *b).map(|(a, b)| (*a, b)).collect()
    };
    let planes = moved(&was.0, f.planes.iter().map(|x| x.guid).collect());
    let lines = moved(&was.1, f.lines.iter().map(|x| x.guid).collect());
    f.rehost(&planes, &lines);
    let forms = moved(&forms_were, f.forms.iter().map(|x| x.guid).collect());
    // A profile family's lines too (`Family::sketch_lines`).
    let sketch_lines = moved(&lines_were, along(f));
    // So do the forms and the lines a path follows; the planes it is drawn on were done with the hosts.
    if f.forms.iter().any(crate::family::Form::routed) {
        let renamed: BTreeMap<_, _> = forms.iter().chain(&sketch_lines).chain(&lines).copied().collect();
        let to = |g: Guid| renamed.get(&g).copied().unwrap_or(g);
        f.forms.iter_mut().filter_map(|x| x.sweep.as_mut()).for_each(|s| s.rename_followed(&to));
    }
    if !forms.is_empty() || !sketch_lines.is_empty() {
        let mut renamed: BTreeMap<_, _> = forms.iter().copied().collect();
        // These relationships name only forms of this definition.
        if !renamed.is_empty() {
            for form in &mut f.forms {
                for cutter in form.cut_by.iter_mut().chain(&mut form.uncut_by).chain(&mut form.joined_by) {
                    if let Some(guid) = renamed.get(cutter) {
                        *cutter = *guid;
                    }
                }
            }
        }
        // Paint follows its form and sketch lines when a copied definition gets its own GUIDs.
        renamed.extend(sketch_lines.iter().copied());
        let guid = |g| renamed.get(&g).copied().unwrap_or(g);
        for paint in f.forms.iter_mut().flat_map(|form| &mut form.paint) {
            paint.face = paint.face.renamed(&guid);
        }
    }
    // Groups of 3D parts follow their forms and nested instances, as those of symbols do below.
    let instances = moved(&instances_were, f.nested_instances.iter().map(|x| x.guid).collect());
    for (moved, of) in [(&forms, true), (&instances, false)] {
        for g in f.groups.iter_mut().flat_map(|g| if of { &mut g.forms } else { &mut g.instances }) {
            if let Some((_, new)) = moved.iter().find(|(old, _)| old == g) {
                *g = *new;
            }
        }
    }
    // Groups follow their symbols when a copied family gets new GUIDs.
    let symbols = moved(&symbols_were, f.symbols.iter().map(|x| x.guid).collect());
    if !symbols.is_empty() {
        for g in f.groups.iter_mut().flat_map(|g| &mut g.symbols) {
            if let Some((_, new)) = symbols.iter().find(|(old, _)| old == g) {
                *g = *new;
            }
        }
    }
    // A dimension follows its form, sketch line, model line or symbol when a copy gets another GUID.
    let mut parts = forms;
    parts.extend(sketch_lines);
    parts.extend(moved(&model_lines_were, f.model_lines.iter().map(|l| l.guid).collect()));
    parts.extend(symbols);
    if !parts.is_empty() {
        f.resolve_dimension_refs(&[], &parts);
    }
}

/// The kinds of part an element holds, as [`element_parts`] names them.
const ELEMENT_PARTS: [&str; 13] = [
    "sketch line",
    "shape point",
    "split line",
    "curtain part",
    "curtain grid",
    "framing edit",
    "wall sweep",
    "wall reveal",
    "fascia",
    "gutter",
    "railing part",
    "railing junction",
    "contour label",
];

/// An element's own parts, in the order [`Model::parts_now`] walks them: its sketch lines, then a floor's or a roof's shape's
/// points and its split lines, then a curtain wall's edited parts, then a wall's framing members' edits, its sweeps and its
/// reveals, a roof's fascias and gutters, then a railing's parts, then a toposolid's contour labels, each with what it is, its
/// place in its list, its id and its GUID.
pub(crate) fn element_parts(e: &Element) -> Vec<(&'static str, usize, Id, Guid)> {
    let mut out: Vec<(&'static str, usize, Id, Guid)> = Vec::new();
    if let Some(lines) = e.sketch() {
        out.extend(lines.iter().enumerate().map(|(k, l)| ("sketch line", k, l.id, l.guid)));
    }
    if let Some(sh) = e.shape().filter(|sh| !sh.is_empty()) {
        out.extend(sh.points.iter().enumerate().map(|(k, x)| ("shape point", k, x.id, x.guid)));
        out.extend(sh.lines.iter().enumerate().map(|(k, x)| ("split line", k, x.id, x.guid)));
    }
    if let Element::Wall(Wall { curtain: Some(c), .. }) = e {
        out.extend(c.parts.iter().enumerate().map(|(k, x)| ("curtain part", k, x.id, x.guid)));
        out.extend(c.grids.iter().enumerate().map(|(k, x)| ("curtain grid", k, x.id, x.guid)));
    }
    if let Element::Wall(w) = e {
        out.extend(w.framing_edits.iter().enumerate().map(|(k, x)| ("framing edit", k, x.id, x.guid)));
        out.extend(w.sweeps.iter().enumerate().map(|(k, x)| ("wall sweep", k, x.id, x.guid)));
        out.extend(w.reveals.iter().enumerate().map(|(k, x)| ("wall reveal", k, x.id, x.guid)));
    }
    if let Element::Roof(r) = e {
        out.extend(r.fascias.iter().enumerate().map(|(k, x)| ("fascia", k, x.id, x.guid)));
        out.extend(r.gutters.iter().enumerate().map(|(k, x)| ("gutter", k, x.id, x.guid)));
    }
    if let Element::Railing(rl) = e {
        out.extend(rl.parts.iter().enumerate().map(|(k, x)| ("railing part", k, x.id, x.guid)));
        out.extend(rl.junctions.iter().enumerate().map(|(k, x)| ("railing junction", k, x.id, x.guid)));
    }
    if let Element::Floor(crate::model::Floor { framing_edits, .. }) | Element::Roof(crate::model::Roof { framing_edits, .. }) = e {
        out.extend(framing_edits.iter().enumerate().map(|(k, x)| ("framing edit", k, x.id, x.guid)));
    }
    if let Element::Toposolid(t) = e {
        out.extend(t.labels.iter().enumerate().map(|(k, x)| ("contour label", k, x.id, x.guid)));
    }
    out
}

/// A floor's or a roof's framing members edited by hand: parts of it, as a wall's are.
fn floor_or_roof_edits(e: &mut Element) -> Option<&mut Vec<crate::framing::edit::MemberEdit>> {
    match e {
        Element::Floor(f) => Some(&mut f.framing_edits),
        Element::Roof(r) => Some(&mut r.framing_edits),
        _ => None,
    }
}

/// Each of an element's own parts' id and GUID, given to `f` in the order of [`element_parts`].
fn element_parts_mut(e: &mut Element, f: &mut dyn FnMut(&mut Id, &mut Guid)) {
    if let Some(lines) = e.sketch_mut() {
        lines.iter_mut().for_each(|l| f(&mut l.id, &mut l.guid));
    }
    if let Some(sh) = e.shape_mut().filter(|sh| !sh.is_empty()) {
        sh.points.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
        sh.lines.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
    if let Element::Wall(Wall { curtain: Some(c), .. }) = e {
        c.parts.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
        c.grids.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
    if let Element::Wall(w) = e {
        w.framing_edits.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
        w.sweeps.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
        w.reveals.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
    if let Element::Roof(r) = e {
        r.fascias.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
        r.gutters.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
    if let Element::Railing(rl) = e {
        rl.parts.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
        rl.junctions.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
    if let Some(edits) = floor_or_roof_edits(e) {
        edits.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
    if let Element::Toposolid(t) = e {
        t.labels.iter_mut().for_each(|x| f(&mut x.id, &mut x.guid));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::engine::Session;
    use crate::model::{Element, FIRST_ID};

    #[test]
    fn parts_are_kept_by_id_and_by_guid_and_a_copy_shares_what_it_didnt_change() {
        let part = |i: usize, guid: Guid| Part { what: "sketch line", of: "floor x".into(), owner: "x".into(), index: i, guid };
        let (a, b, c) = (Guid::new(), Guid::new(), Guid::new());
        let mut parts: Parts = [(999_000, part(0, a)), (999_001, part(1, b)), (5_000, part(2, c))].into_iter().collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts.iter().map(|(id, _)| id).collect::<Vec<_>>(), [5_000, 999_000, 999_001]);
        assert_eq!((parts.first_id(), parts.last_id()), (Some(5_000), Some(999_001)));
        assert_eq!((parts.by_guid(a), parts.by_guid(c)), (Some(999_000), Some(5_000)));
        let copy = parts.clone();
        assert_eq!(copy, parts);
        // Two parts of one GUID (out of step): the other keeps it when one goes.
        parts.insert(999_002, part(3, a));
        assert_ne!(copy, parts);
        assert_eq!(parts.remove(999_000).map(|p| p.index), Some(0));
        assert_eq!(parts.by_guid(a), Some(999_002));
        assert_eq!(parts.remove(999_002).map(|p| p.guid), Some(a));
        assert_eq!(parts.by_guid(a), None);
        assert_eq!(parts.remove(999_002), None);
        // A part given again with another GUID.
        parts.insert(5_000, part(2, b));
        assert_eq!((parts.by_guid(c), parts.len()), (None, 2));
        parts.remove(999_001);
        assert_eq!(parts.by_guid(b), Some(5_000));
        // What the copy didn't change, it shares; and it holds what it held.
        assert_eq!(copy.len(), 3);
        assert_eq!(copy.by_guid(a), Some(999_000));
    }

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    #[test]
    fn parts_registry_omits_a_plane_that_recovers_its_datum_guid() {
        let mut s = Session::new();
        let m = s.model_mut();
        let family = m.families.values_mut().find(|f| f.planes.iter().any(|p| p.guid == crate::family::REF_LEVEL)).unwrap();
        family.planes.iter_mut().find(|p| p.guid == crate::family::REF_LEVEL).unwrap().guid = Guid::default();
        m.sync_library_with(&mut |_, kind, _| {
            assert!(kind.is_none());
            crate::family::REF_LEVEL
        });
        assert!(m.library.part_by_guid(crate::family::REF_LEVEL).is_none());
        assert!(m.library_in_step());
    }

    #[test]
    fn parts_registry_follows_swapped_guids_and_a_removed_layer() {
        let mut m = Model::new("Layers");
        let name = "Exterior - 300mm";
        let layers = &mut m.types.wall.get_mut(name).unwrap().layers;
        let (first, second) = (layers[0].clone(), layers[1].clone());
        layers[0].guid = second.guid;
        layers[1].guid = first.guid;
        m.sync_library();
        assert_eq!(m.library.part_by_guid(second.guid).unwrap().0, first.id);
        assert_eq!(m.library.part_by_guid(first.guid).unwrap().0, second.id);
        assert!(m.library_in_step());

        m.types.wall.get_mut(name).unwrap().layers.remove(0);
        m.sync_library();
        assert!(m.library.part(first.id).is_none());
        assert!(m.library.part_by_guid(second.guid).is_none());
        let (id, part) = m.library.part_by_guid(first.guid).unwrap();
        assert_eq!((id, part.index), (second.id, 0));
        assert!(m.library_in_step());
    }

    #[test]
    fn a_layer_keeps_its_guid_when_others_are_put_in_taken_out_or_moved_round_it() {
        let layer = |f: &str, m: &str, t: f64| json!({"function": f, "material": m, "thickness": t});
        let mut s = Session::new();
        let mut give = |layers: Value| -> Vec<Guid> {
            s.execute("type", &json!({"category": "wall", "name": "T", "layers": layers})).unwrap();
            s.model.types.wall["T"].layers.iter().map(|l| l.guid).collect()
        };
        let brick = || layer("finish", "Brick", 90.0);
        let gyp = || layer("finish", "Gypsum board", 13.0);
        let stud = || layer("structure", "Timber", 140.0);
        let first = give(json!([brick(), stud()]));
        let (b, st) = (first[0], first[1]);
        // One put in front: the others are who they were.
        let three = give(json!([gyp(), brick(), stud()]));
        assert_eq!(three[1..], [b, st]);
        assert!(!first.contains(&three[0]));
        // Another like it behind.
        let four = give(json!([gyp(), brick(), stud(), gyp()]));
        assert_eq!(four[..3], three[..]);
        // The first taken out, the last is still the last.
        assert_eq!(give(json!([brick(), stud(), gyp()])), [b, st, four[3]]);
        // Made of something else, or thicker, at its place: the same layer.
        assert_eq!(give(json!([layer("finish", "Concrete", 90.0), layer("structure", "Timber", 184.0), gyp()])), [b, st, four[3]]);
        // Moved past the others.
        assert_eq!(give(json!([gyp(), layer("finish", "Concrete", 90.0), stud()])), [four[3], b, st]);
        // Turned inside out, each layer is still itself, two of one function past the ones that stay.
        let board = || layer("substrate", "Concrete", 15.0);
        let out = give(json!([brick(), board(), stud(), gyp()]));
        let back = give(json!([gyp(), board(), stud(), brick()]));
        assert_eq!(back, [out[3], out[1], out[2], out[0]]);
        assert_eq!(give(json!([brick(), stud(), board(), gyp()])), [out[0], out[2], out[1], out[3]]);
        // Fewer, and in another order: those left are themselves.
        assert_eq!(give(json!([stud(), brick()])), [out[2], out[0]]);
        let b = out[0];
        // By its GUID it is that one wherever it stands, and no other takes it.
        let mut own = stud();
        own["guid"] = json!(b);
        let named = give(json!([own, layer("finish", "Concrete", 90.0)]));
        assert_eq!(named[0], b);
        assert_ne!(named[1], b);
        // Named by its id alone or by its GUID alone, wherever it stands, it is that one in both.
        let held = |s: &Session| s.model.types.wall["T"].layers.iter().map(|l| (l.id, l.guid)).collect::<Vec<_>>();
        let mut s = Session::new();
        s.execute("type", &json!({"category": "wall", "name": "T", "layers": [brick(), stud()]})).unwrap();
        let were = held(&s);
        let (mut by_id, mut by_guid) = (brick(), stud());
        (by_id["id"], by_guid["guid"]) = (json!(were[0].0), json!(were[1].1));
        s.execute("type", &json!({"category": "wall", "name": "T", "layers": [by_guid, gyp(), by_id]})).unwrap();
        let now = held(&s);
        assert_eq!([now[0], now[2]], [were[1], were[0]]);
    }

    #[test]
    fn parts_sync_for_an_added_family_form_preserves_wall_revision_and_type_storage() {
        fn gstr(n: u32) -> String {
            format!("9e01c000-0000-4000-8000-{n:012}")
        }
        fn guid(n: u32) -> Guid {
            Guid::parse(&gstr(n)).unwrap()
        }
        // A rectangle's four lines, GUIDs `n` to `n + 3`.
        fn rect(n: u32, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Value> {
            let line = |n: u32, a: [f64; 2], b: [f64; 2]| json!({"guid": gstr(n), "start": a, "end": b});
            vec![
                line(n, [x0, y0], [x1, y0]),
                line(n + 1, [x1, y0], [x1, y1]),
                line(n + 2, [x1, y1], [x0, y1]),
                line(n + 3, [x0, y1], [x0, y0]),
            ]
        }
        fn boxed() -> Value {
            json!({"guid": gstr(100), "sketch": rect(1, 0.0, 0.0, 1000.0, 500.0), "from": 0, "to": 300, "material": "Concrete"})
        }

        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}))["ids"][0].as_u64().unwrap();
        run(&mut s, "family", json!({"name": "Box", "category": "generic", "types": {"A": {}}, "forms": [boxed()]}));
        let before = Arc::clone(&s.model);
        let revision = before.elements.revision(wall).unwrap();
        let second = json!({"guid": gstr(500), "sketch": rect(501, 2000.0, 0.0, 2500.0, 500.0), "from": 0, "to": 300});
        run(&mut s, "family", json!({"name": "Box", "forms": [&before.families["Box"].forms[0], second]}));

        for (id, part) in before.library.parts() {
            assert_eq!(s.model.library.part_by_guid(part.guid), Some((id, part)), "existing {}", part.name());
        }
        let form = &s.model.families["Box"].forms[1];
        assert_eq!(form.guid, guid(500));
        let registered = s.model.library.part(form.id).unwrap();
        assert_eq!((registered.what, registered.owner.as_str(), registered.index, registered.guid), ("form", "Box", 1, form.guid));
        let lines: Vec<_> = form.all_lines().map(|line| (line.id, line.guid)).collect();
        assert_eq!(lines.len(), 4);
        for (i, (id, line_guid)) in lines.into_iter().enumerate() {
            assert_eq!(line_guid, guid(501 + i as u32));
            let registered = s.model.library.part(id).unwrap();
            assert_eq!(
                (registered.what, registered.owner.as_str(), registered.index, registered.guid),
                ("sketch line", "Box", 4 + i, line_guid)
            );
        }
        assert!(s.model.library_in_step());
        let locality = (s.model.types.same_allocation(&before.types), s.model.elements.revision(wall), s.model.elements.touched());
        eprintln!(
            "family edit: wall {wall}, revision {revision:?} -> {:?}, types shared {}, touched {:?}",
            locality.1, locality.0, locality.2
        );
        let after = s.model.to_json().unwrap();
        run(&mut s, "undo", json!({}));
        assert_eq!(s.model.to_json().unwrap(), before.to_json().unwrap());
        run(&mut s, "redo", json!({}));
        assert_eq!(s.model.to_json().unwrap(), after);
        assert_eq!(locality, (true, Some(revision), Some(Default::default())), "a family-only edit leaves every project element alone");
    }

    fn temp(name: &str) -> String {
        std::env::temp_dir().join(format!("bimcraft-library-{name}-{}.bimcraft", std::process::id())).to_string_lossy().into_owned()
    }

    /// A project with something of every kind its elements name: a wall of a layered type, a project parameter it holds, a
    /// phase it's made in, a design option, a material painted on it, a view with a template, a filter and a phase filter.
    fn project() -> (Session, Id) {
        let mut s = Session::new();
        s.script(
            r#"phase {"name": "Survey", "before": "Existing"}
option {"set": "Roofs", "options": ["Flat", "Pitched"]}
parameter {"name": "Fire Rating", "kind": "text", "categories": ["wall"]}
filter {"name": "Long", "categories": ["wall"]}
template {"name": "Plans", "from": 100000}"#,
        )
        .unwrap();
        let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Exterior - 300mm"}))["ids"][0].as_u64().unwrap();
        run(
            &mut s,
            "modify",
            json!({"id": w, "params": {"Fire Rating": "EI 60", "Phase Created": "Survey", "Design Option": "Roofs: Flat"}}),
        );
        run(&mut s, "paint", json!({"id": w, "face": "exterior", "material": "Timber"}));
        run(&mut s, "graphics", json!({"view": 100000, "template": "Plans"}));
        run(
            &mut s,
            "graphics",
            json!({"view": 100001, "filters": [{"filter": "Long", "hidden": true}], "phase_filter": "Show New", "options": {"Roofs": "Pitched"}}),
        );
        (s, w)
    }

    #[test]
    fn every_library_entry_has_an_id_counting_down_and_a_guid_and_elements_still_count_up() {
        let s = Session::new();
        let m = &s.model;
        assert!(m.library_in_step() && m.library.len() > 50, "{}", m.library.len());
        let ids: Vec<Id> = m.library.entries().map(|(id, _)| id).collect();
        assert_eq!(ids.last(), Some(&LAST_ID), "from the top down");
        assert!(ids.iter().all(|id| (FIRST_ID..=LAST_ID).contains(id) && !m.elements.contains_key(*id)));
        assert_eq!(m.elements.keys().copied().collect::<Vec<_>>(), [100_000, 100_001], "the levels: elements count up");
        let brick = m.library.id(&Kind::Material, "Brick").unwrap();
        assert_eq!(m.library.get(brick).map(|e| e.name.as_str()), Some("Brick"));
        assert!(m.library.guid(&Kind::Type("wall".into()), "Generic - 200mm").is_some());
        assert!(m.library.id(&Kind::Phase, "New Construction").is_some());
        assert_eq!(m.check(), Ok(()));
    }

    #[test]
    fn a_file_holds_the_guid_of_whatever_it_names_and_opens_as_it_was() {
        let (s, w) = project();
        let m = &s.model;
        let g = |kind: Kind, name: &str| json!(m.library.guid(&kind, name).unwrap().to_string());
        let file: Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
        assert_eq!(file["format"], crate::model::FORMAT);
        let wall = &file["elements"][w.to_string()];
        assert_eq!(wall["type"], g(Kind::Type("wall".into()), "Exterior - 300mm"));
        let params = wall["params"].as_object().unwrap();
        let rating = m.library.guid(&Kind::Parameter, "Fire Rating").unwrap().to_string();
        assert_eq!(params[&rating], "EI 60", "keyed by the parameter's GUID: {params:?}");
        assert_eq!(params["Phase Created"], g(Kind::Phase, "Survey"));
        assert_eq!(params["Design Option"], g(Kind::DesignOption, "Roofs: Flat"));
        assert_eq!(params["Paint"]["exterior"], g(Kind::Material, "Timber"));
        assert_eq!(file["types"]["wall"]["Exterior - 300mm"]["layers"][0]["material"], g(Kind::Material, "Brick"));
        assert_eq!(file["elements"]["100000"]["graphics"]["template"], g(Kind::ViewTemplate, "Plans"));
        let up = &file["elements"]["100001"]["graphics"];
        assert_eq!(up["filters"][0]["filter"], g(Kind::ViewFilter, "Long"));
        assert_eq!(up["phase_filter"], g(Kind::PhaseFilter, "Show New"));
        let roofs = m.library.guid(&Kind::OptionSet, "Roofs").unwrap().to_string();
        assert_eq!(up["options"][&roofs], g(Kind::DesignOption, "Roofs: Pitched"));
        assert_eq!(file["option_sets"]["Roofs"]["primary"], g(Kind::DesignOption, "Roofs: Flat"));
        assert!(file["library"].as_object().is_some_and(|l| l.len() == m.library.len()));
        // Read back: the same project, names and all.
        let back = Model::from_json(&m.to_json().unwrap()).unwrap();
        assert_eq!(back, **m);
    }

    #[test]
    fn a_rename_keeps_an_entrys_id_and_guid_and_changes_nothing_a_file_holds_but_its_name() {
        let (mut s, _) = project();
        let before: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        let key = |m: &Model, kind: Kind, name: &str| (m.library.id(&kind, name), m.library.guid(&kind, name));
        let was = [
            key(&s.model, Kind::Material, "Brick"),
            key(&s.model, Kind::Parameter, "Fire Rating"),
            key(&s.model, Kind::Phase, "Survey"),
            key(&s.model, Kind::OptionSet, "Roofs"),
            key(&s.model, Kind::DesignOption, "Roofs: Flat"),
            key(&s.model, Kind::Family, "Sofa"),
        ];
        s.script(
            r#"material {"name": "Brick", "rename": "Clay brick"}
parameter {"name": "Fire Rating", "rename": "Fire Resistance"}
phase {"name": "Survey", "rename": "As Found"}
option {"set": "Roofs", "option": "Flat", "rename": "Level"}
option {"set": "Roofs", "rename": "Roof Studies"}
family {"name": "Sofa", "rename": "Couch"}"#,
        )
        .unwrap();
        let now = [
            key(&s.model, Kind::Material, "Clay brick"),
            key(&s.model, Kind::Parameter, "Fire Resistance"),
            key(&s.model, Kind::Phase, "As Found"),
            key(&s.model, Kind::OptionSet, "Roof Studies"),
            key(&s.model, Kind::DesignOption, "Roof Studies: Level"),
            key(&s.model, Kind::Family, "Couch"),
        ];
        assert_eq!(now, was);
        // What the elements, the types and the views hold is as it was: only the names, and the definitions keyed by them,
        // say otherwise.
        let after: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(after["elements"], before["elements"]);
        assert_eq!(after["types"], before["types"]);
    }

    #[test]
    fn a_command_takes_a_library_entry_by_its_guid_wherever_it_takes_its_name_and_elements_show_their_types() {
        let mut s = Session::new();
        let exterior = s.model.library.guid(&Kind::Type("wall".into()), "Exterior - 300mm").unwrap();
        let w = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": exterior.to_string()}))["ids"][0].as_u64().unwrap();
        let Some(Element::Wall(wall)) = s.model.elements.get(w) else { panic!() };
        assert_eq!(wall.type_name, "Exterior - 300mm");
        let e = crate::element_json(&s.model, w);
        assert_eq!((e["type"].clone(), e["type_guid"].clone()), (json!("Exterior - 300mm"), json!(exterior.to_string())));
        let r = run(&mut s, "library", json!({"kind": "material", "name": "Brick"}));
        assert_eq!(r["count"], 1);
        assert_eq!(r["library"][0]["guid"], json!(s.model.library.guid(&Kind::Material, "Brick").unwrap().to_string()));
        // Select by ID finds the library too, which isn't selected; IDs of Selection names it.
        let brick = s.model.library.id(&Kind::Material, "Brick").unwrap();
        let r = run(&mut s, "select_by_id", json!({"text": format!("{brick} {w}")}));
        assert_eq!((r["ids"].clone(), r["library"].clone()), (json!([w]), json!([brick])));
        let r = run(&mut s, "ids_of", json!({"ids": [brick]}));
        assert_eq!((r["elements"][0]["category"].clone(), r["elements"][0]["name"].clone()), (json!("material"), json!("Brick")));
        // A name that is a GUID can't be told from one: refused.
        let e = s.execute("material", &json!({"name": "3f2a9c1e-0000-4000-8000-000000000001", "color": [1, 2, 3]})).unwrap_err();
        assert!(e.contains("a name isn't a GUID"), "{e}");
    }

    #[test]
    fn a_file_from_before_library_guids_opens_with_them() {
        let (s, w) = project();
        // As format 1 wrote it: names where GUIDs are now, no library.
        let mut old = serde_json::to_value(&*s.model).unwrap();
        old["format"] = json!(1);
        old.as_object_mut().unwrap().remove("library");
        let m = Model::from_json(&old.to_string()).unwrap();
        assert!(m.library_in_step());
        let Some(Element::Wall(wall)) = m.elements.get(w) else { panic!() };
        assert_eq!((wall.type_name.as_str(), wall.params["Fire Rating"].as_str()), ("Exterior - 300mm", Some("EI 60")));
        assert_eq!(m.check(), Ok(()));
    }

    #[test]
    fn insert_from_file_matches_the_library_by_guid_then_by_name_and_brings_the_rest_with_its_guids() {
        // Two projects from one: this one, and the other, which renames a material, makes a type of its own made of it,
        // and a type of the name of one this project makes apart.
        let (base, _) = project();
        let mut here = Session::new();
        here.reset(Model::from_json(&base.model.to_json().unwrap()).unwrap(), None);
        let mut other = Session::new();
        other.reset(Model::from_json(&base.model.to_json().unwrap()).unwrap(), None);
        other
            .script(
                r#"material {"name": "Brick", "rename": "Red brick"}
type {"category": "wall", "name": "Thin", "layers": [{"material": "Red brick", "thickness": 90}]}
type {"category": "wall", "name": "Partition", "thickness": 110}"#,
            )
            .unwrap();
        let thin = run(&mut other, "wall", json!({"points": [[0, 2000], [4000, 2000]], "type": "Thin"}))["ids"][0].as_u64().unwrap();
        let inner = run(&mut other, "wall", json!({"points": [[0, 4000], [4000, 4000]], "type": "Partition"}))["ids"][0].as_u64().unwrap();
        // Here, a type of that name too, made apart: another GUID.
        run(&mut here, "type", json!({"category": "wall", "name": "Partition", "thickness": 100}));
        let path = temp("other");
        run(&mut other, "save", json!({"path": path}));
        let r = run(&mut here, "insert", json!({"path": path, "ids": [thin, inner]}));
        let _ = std::fs::remove_file(&path);
        let (m, o) = (&here.model, &other.model);
        let wall = Kind::Type("wall".into());
        // A material this project has by GUID is its own, under the name it has here: the type that came in is made of it.
        assert_eq!(m.library.guid(&Kind::Material, "Brick"), o.library.guid(&Kind::Material, "Red brick"));
        assert!(!m.materials.contains_key("Red brick"));
        assert_eq!(m.types.wall["Thin"].layers[0].material, "Brick");
        // A type it hasn't comes in, with its GUID.
        assert_eq!(m.library.guid(&wall, "Thin"), o.library.guid(&wall, "Thin"));
        assert!(r["library"].as_array().unwrap().contains(&json!("wall type: Thin")), "{r}");
        // One it has by name, though not by GUID, is this project's, as it is here.
        assert_ne!(m.library.guid(&wall, "Partition"), o.library.guid(&wall, "Partition"));
        assert_eq!(m.types.wall["Partition"].thickness, 100.0);
        let id = r["ids"][inner.to_string()].as_u64().unwrap();
        assert_eq!(crate::element_json(m, id)["thickness"], 100.0);
        assert_eq!(m.check(), Ok(()));
    }

    /// A family of a box, a type of it and a component of the type, its instance parameter of a material set, with a
    /// plan symbol: the parts and the references a family makes.
    fn boxed() -> (Session, Id) {
        let mut s = Session::new();
        run(
            &mut s,
            "family",
            json!({
                "name": "Box",
                "parameters": [{"name": "Side", "value": 600}, {"name": "Finish", "kind": "material", "instance": true, "value": "Timber"}],
                "types": {"Small": {"Side": 400}, "Large": {}},
                "forms": [
                    {"profile": [[0, 0], ["Side", 0], ["Side", "Side"], [0, "Side"]], "to": "Side", "material": "Finish"},
                    {"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 50, "material": "Metal"}
                ],
            }),
        );
        let c = run(&mut s, "component", json!({"family": "Box", "type": "Small", "at": [0, 0], "params": {"Finish": "Brick"}}))["id"]
            .as_u64()
            .unwrap();
        (s, c)
    }

    #[test]
    fn every_layer_form_and_symbol_and_every_family_type_and_parameter_has_an_id_and_a_guid() {
        let (s, _) = boxed();
        let m = &s.model;
        let parts: Vec<(Id, Part)> = m.parts_now();
        assert!(parts.iter().any(|(_, p)| p.what == "layer" && p.of == "wall type Exterior - 300mm" && p.index == 3));
        assert!(parts.iter().any(|(_, p)| p.what == "form" && p.of == "family Box" && p.index == 1));
        assert!(parts.iter().any(|(_, p)| p.what == "symbol"), "the door families' swings");
        let mut ids: Vec<Id> = parts.iter().map(|(id, _)| *id).collect();
        ids.extend(m.library.entries().map(|(id, _)| id));
        ids.extend(m.elements.keys());
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "one id space: no id twice");
        assert!(parts.iter().all(|(id, p)| *id >= FIRST_ID && !p.guid.is_nil() && m.library.part(*id) == Some(p)));
        for (kind, name) in [(Kind::FamilyType, "Box: Small"), (Kind::FamilyParameter, "Box: Finish")] {
            assert!(m.library.guid(&kind, name).is_some(), "{name}");
        }
        assert_eq!(m.elements.keys().next_back(), Some(&100_002), "elements still count up: the levels, then the component");
        assert_eq!(m.check(), Ok(()));
        let l = s.model.library.part(parts[0].0).unwrap().name();
        assert!(l.starts_with("layer 1 of "), "{l}");
    }

    #[test]
    fn a_file_names_a_family_type_parameter_and_material_by_guid_and_its_parts_hold_theirs() {
        let (s, c) = boxed();
        let m = &s.model;
        let g = |kind: Kind, name: &str| json!(m.library.guid(&kind, name).unwrap().to_string());
        let file: Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
        let comp = &file["elements"][c.to_string()];
        assert_eq!((comp["family"].clone(), comp["type"].clone()), (g(Kind::Family, "Box"), g(Kind::FamilyType, "Box: Small")));
        let finish = m.library.guid(&Kind::FamilyParameter, "Box: Finish").unwrap().to_string();
        assert_eq!(comp["params"][&finish], g(Kind::Material, "Brick"), "its instance value, keyed by the parameter's GUID: {comp}");
        let family = &file["families"]["Box"];
        assert_eq!(family["forms"][1]["material"], g(Kind::Material, "Metal"));
        assert_eq!(family["forms"][0]["material"], "Finish", "a family's own parameter, by name, as its formulas name it");
        assert_eq!(family["parameters"][1]["value"], g(Kind::Material, "Timber"));
        let form = m.families["Box"].forms[0].clone();
        assert_eq!((family["forms"][0]["id"].clone(), family["forms"][0]["guid"].clone()), (json!(form.id), json!(form.guid.to_string())));
        let back = Model::from_json(&m.to_json().unwrap()).unwrap();
        assert_eq!(back, **m);
    }

    #[test]
    fn a_part_keeps_its_id_and_guid_where_it_stays_in_its_list_and_a_new_one_gets_its_own() {
        let (mut s, _) = boxed();
        let ident = |m: &Model| m.types.wall["Exterior - 300mm"].layers.iter().map(|l| (l.id, l.guid)).collect::<Vec<_>>();
        let before = ident(&s.model);
        // The layers given again, as an agent or the type dialog gives them: no ids. The plaster thicker, a layer more.
        let layers = json!([
            {"function": "finish", "material": "Brick", "thickness": 100},
            {"function": "thermal", "material": "Insulation", "thickness": 50},
            {"function": "structure", "material": "Concrete block", "thickness": 140},
            {"function": "finish", "material": "Plaster", "thickness": 15},
            {"function": "finish", "material": "Plaster", "thickness": 5}
        ]);
        run(&mut s, "type", json!({"category": "wall", "name": "Exterior - 300mm", "layers": layers}));
        let after = ident(&s.model);
        assert_eq!(after[..4], before[..], "each at its place keeps them");
        assert!(!before.contains(&after[4]) && after[4].0 >= FIRST_ID);
        // A family's forms, the same.
        let forms = |m: &Model| m.families["Box"].forms.iter().map(|f| (f.id, f.guid)).collect::<Vec<_>>();
        let was = forms(&s.model);
        let mut given = serde_json::to_value(&s.model.families["Box"].forms).unwrap();
        for f in given.as_array_mut().unwrap() {
            f.as_object_mut().unwrap().retain(|k, _| k != "id" && k != "guid");
        }
        given[1]["to"] = json!(80);
        run(&mut s, "family", json!({"name": "Box", "forms": given}));
        assert_eq!(forms(&s.model), was);
        // A type made from another's layers as `inspect` shows them, ids and all: a copy, with ids and GUIDs of its own.
        let copied = serde_json::to_value(&s.model.types.wall["Exterior - 300mm"].layers).unwrap();
        run(&mut s, "type", json!({"category": "wall", "name": "Copy", "layers": copied}));
        let copy: Vec<(Id, Guid)> = s.model.types.wall["Copy"].layers.iter().map(|l| (l.id, l.guid)).collect();
        assert!(copy.iter().all(|c| !after.contains(c) && !after.iter().any(|a| a.0 == c.0 || a.1 == c.1)), "{copy:?}");
        assert_eq!(ident(&s.model), after, "the original keeps its own");
        assert_eq!(s.model.check(), Ok(()));
    }

    #[test]
    fn a_file_from_before_the_line_and_fill_styles_opens_with_every_part_keeping_its_id() {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        // Written as 0.8 writes a project: no line patterns or styles, fill patterns or region types, and so none of their
        // entries; the parts (layers, forms, symbols) hold ids below the entries that were there.
        let mut m = (*s.model).clone();
        (m.line_patterns, m.line_styles, m.fill_patterns, m.region_types) = Default::default();
        // The library made again, as 0.8 made it: the entries from the top down, and the parts right below the last of them.
        m.library = Default::default();
        m.forget_parts();
        m.sync_library();
        let mut file: Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
        for key in ["line_patterns", "line_styles", "fill_patterns", "region_types"] {
            file.as_object_mut().unwrap().remove(key);
        }
        file["format"] = json!(5);
        let (opened, left_out) = Model::read(&file.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        let ids = |m: &Model| m.parts_now().into_iter().map(|(id, p)| (id, p.guid)).collect::<Vec<_>>();
        let (was, now) = (ids(&m), ids(&opened));
        assert!(was.len() > 100, "{} parts", was.len());
        let renumbered = was.iter().zip(&now).filter(|(a, b)| a != b).count();
        assert_eq!((renumbered, was.len()), (0, now.len()), "{renumbered} of {} parts have an id they did not have", was.len());
        // The entries the file lacked are there, below the parts, and nothing has an id twice.
        assert!(opened.library.id(&Kind::LineStyle, "Thin Lines").is_some());
        assert!(opened.library_in_step());
        let all: std::collections::BTreeSet<Id> = opened.library.entries().map(|(id, _)| id).chain(now.iter().map(|(id, _)| *id)).collect();
        assert_eq!(all.len(), opened.library.entries().count() + now.len());
    }

    #[test]
    fn a_family_renamed_keeps_its_types_and_parameters_guids_and_what_uses_them_is_unchanged_in_a_file() {
        let (mut s, c) = boxed();
        let before: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        let ty = s.model.library.guid(&Kind::FamilyType, "Box: Small");
        let param = s.model.library.guid(&Kind::FamilyParameter, "Box: Finish");
        run(&mut s, "family", json!({"name": "Box", "rename": "Crate"}));
        assert_eq!(s.model.library.guid(&Kind::FamilyType, "Crate: Small"), ty);
        assert_eq!(s.model.library.guid(&Kind::FamilyParameter, "Crate: Finish"), param);
        let after: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
        assert_eq!(after["elements"][c.to_string()], before["elements"][c.to_string()]);
    }

    #[test]
    fn insert_from_file_brings_a_family_with_its_types_parameters_and_forms_guids() {
        let (other, c) = boxed();
        let path = temp("family");
        let mut o = Session::new();
        o.reset((*other.model).clone(), None);
        run(&mut o, "save", json!({"path": path}));
        let mut here = Session::new();
        let r = run(&mut here, "insert", json!({"path": path, "ids": [c]}));
        let _ = std::fs::remove_file(&path);
        let (m, from) = (&here.model, &other.model);
        for (kind, name) in [(Kind::Family, "Box"), (Kind::FamilyType, "Box: Small"), (Kind::FamilyParameter, "Box: Finish")] {
            assert_eq!(m.library.guid(&kind, name), from.library.guid(&kind, name), "{name}: {r}");
        }
        let guids = |m: &Model| m.families["Box"].forms.iter().map(|f| f.guid).collect::<Vec<_>>();
        assert_eq!(guids(m), guids(from), "the forms keep theirs");
        let id = r["ids"][c.to_string()].as_u64().unwrap();
        let Some(Element::Component(comp)) = m.elements.get(id) else { panic!() };
        assert_eq!((comp.family.as_str(), comp.type_name.as_str(), comp.params["Finish"].as_str()), ("Box", "Small", Some("Brick")));
        assert_eq!(m.check(), Ok(()));
    }

    #[test]
    fn select_by_id_finds_a_layer_and_ids_of_names_it() {
        let (mut s, _) = boxed();
        let layer = s.model.types.wall["Exterior - 300mm"].layers[1].clone();
        let r = run(&mut s, "select_by_id", json!({"text": layer.guid.to_string()}));
        assert_eq!(r["library"], json!([layer.id]));
        let r = run(&mut s, "ids_of", json!({"ids": [layer.id]}));
        assert_eq!(
            (r["elements"][0]["category"].clone(), r["elements"][0]["name"].clone()),
            (json!("layer"), json!("layer 2 of wall type Exterior - 300mm"))
        );
        let r = run(&mut s, "library", json!({"kind": "form", "name": "Box"}));
        assert_eq!(r["parts"].as_array().map(Vec::len), Some(2));
    }
}
