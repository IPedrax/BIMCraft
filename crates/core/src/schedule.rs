//! Schedules: one row per element of a category, as a schedule view lists them. Its fields are its
//! columns: its category's own, the project parameters for it and, for components, their families'
//! parameters; or calculated, worked out from the others by a formula, as a family's are. Its
//! filters keep the elements every one of them holds for; its rows sort by its sort fields in turn
//! (a phase by its place in the project's order, not its name) and, grouped, come together into one
//! row for each set of their values. A multi-category schedule (`MULTI`) lists the elements of several
//! categories, with the fields they share.

use bimcraft_i18n::{msg, ui_msg};

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::{category, element_json_with};
use crate::family::{self, MAX_FORMULA};
use crate::language::Language;
use crate::model::{Element, Id, MAX_COORD, MAX_TEXT, Model, ParameterKind, Schedule};
use crate::phasing;
use crate::rooms::Rooms;
use crate::units::Units;

/// What a field holds, and so how a schedule shows it and a formula reads it: text, a number, a
/// length (mm), an area (m²), a volume (m³), or yes or no (1 or 0 to a formula).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    #[default]
    Number,
    Length,
    Area,
    Volume,
    YesNo,
}

/// A schedule's column: one of its category's fields, or, with `formula`, a calculated one of its
/// own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    /// A formula over the row's other fields, as a family's are: lengths in mm, areas in m².
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// What a calculated field comes to: a number unless it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    /// Its column's heading, when it isn't its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// Summed in a totals row under the rows, and over each group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub total: bool,
}

/// How a filter holds a field's value up to its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Op {
    Equals,
    NotEquals,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Contains,
    NotContains,
    BeginsWith,
    NotBeginsWith,
    EndsWith,
    NotEndsWith,
    HasValue,
    HasNoValue,
}

/// A schedule keeps the elements whose `field` holds `op` to `value` (text in any case).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub field: String,
    pub op: Op,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    pub field: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// The most fields, filters or sort fields a schedule has.
pub const MAX_FIELDS: usize = 64;

/// A column of a table: its heading, and what its cells hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub heading: String,
    pub kind: Kind,
}

pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    /// The elements each row lists: one, or a group's.
    pub ids: Vec<Vec<Id>>,
    /// Its total fields' sums, each under its column, `null` under the rest; none without one.
    pub totals: Option<Vec<Value>>,
}

/// What a table is of: a schedule element, or one every project has, by its category.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TableKey {
    /// A schedule element, by its GUID.
    Element(crate::ids::Guid),
    /// One every project has, by its category ([`VIEWS`]), while it is not the project's own.
    Builtin(String),
}

/// The schedules every project has, as views: each one's category, and its name. Each is the
/// project's own once it's placed on a sheet or changed.
pub const VIEWS: [(&str, &str); 7] = [
    ("room", msg!("Room Schedule")),
    ("door", msg!("Door Schedule")),
    ("window", msg!("Window Schedule")),
    ("wall", msg!("Wall Schedule")),
    ("floor", msg!("Floor Schedule")),
    ("level", msg!("Level Schedule")),
    ("sheet", msg!("Sheet List")),
];

/// One of the schedules every project has, by its name (in any of the languages, in any case) or,
/// with no name, its category: its category, and its English name.
pub fn builtin(name: Option<&str>, cat: Option<&str>) -> Option<(&'static str, &'static str)> {
    match (name, cat) {
        (Some(n), _) => {
            let n = n.trim().to_lowercase();
            VIEWS.iter().find(|(_, en)| Language::ALL.iter().any(|l| l.word(en).to_lowercase() == n)).copied()
        }
        (None, Some(cat)) => VIEWS.iter().find(|(c, _)| *c == cat).copied(),
        (None, None) => None,
    }
}

/// The project's own schedule of category `cat` every project has, once it has been made the project's: flagged
/// `standard`, or in a file from before the flag, named the built-in one.
pub fn standard_id(m: &Model, cat: &str) -> Option<Id> {
    m.lookup().rare("schedule").find(|id| match m.elements.get(*id) {
        Some(Element::Schedule(sc)) => {
            sc.category() == cat && (sc.standard || builtin(Some(&sc.name), None).is_some_and(|(of, _)| of == cat))
        }
        _ => false,
    })
}

/// The project's schedule named `name`: one every project has, whatever language or case names it, or that category's
/// standard schedule once it has a name of its own; else the one of that name.
pub fn named(m: &Model, name: &str) -> Option<Id> {
    let twin = builtin(Some(name), None);
    if let Some((cat, _)) = twin
        && let Some(id) = standard_id(m, cat)
    {
        return Some(id);
    }
    m.lookup().rare("schedule").find(|id| match m.elements.get(*id) {
        Some(Element::Schedule(sc)) if twin.is_some() => builtin(Some(&sc.name), None) == twin,
        Some(Element::Schedule(sc)) => sc.name == name,
        _ => false,
    })
}

/// The schedule of category `cat` every project has: the project's own once it's made it so, else
/// as every project has it, named in its language.
pub fn standard(m: &Model, cat: &str) -> (Option<Id>, Schedule) {
    let name = VIEWS.iter().find(|(c, _)| *c == cat).map_or("", |(_, n)| *n);
    match standard_id(m, cat).and_then(|id| Some((id, m.elements.get(id)?))) {
        Some((id, Element::Schedule(sc))) => (Some(id), sc.clone()),
        _ => (None, Schedule { name: m.language.word(name).to_string(), of: cat.to_string(), ..Schedule::default() }),
    }
}

/// Where a category's own field comes from: its element's JSON (`element_json`) under a key (a
/// number missing there is 0), its level's name, metres there in mm, a railing's path's length, or
/// 1, to count it.
#[derive(Clone, Copy)]
enum From {
    Key(&'static str),
    /// The id of the element it points at under a key (by GUID in its JSON).
    Ref(&'static str),
    Level,
    Metres(&'static str),
    PathLength,
    Count,
    /// A yes or no in the element's JSON under a key (no where it has none).
    Flag(&'static str),
    /// A value among the element's parameters, under the field's own name (its phases, its design option).
    Param,
    /// A family's value, under a key of its `values`, mm²: an area shown in m².
    FamilyArea(&'static str),
    /// How a door or a window opens, in the project's language.
    Operation,
    /// Its element's category, as elements name theirs: `wall`.
    Category,
    /// What its element is made of: its type's structure layer's material (or its thickest's), a run's type's, or a
    /// family's first material parameter's.
    Material,
    /// Its element's own category's field of the same name, holding the same; for an area, a wall's length by its
    /// height, a door's or a window's width by its height, a roof's plan area.
    Shared,
}

type Own = (&'static str, Kind, From);

const ID: Own = ("Id", Kind::Number, From::Key("id"));
const TYPE: Own = ("Type", Kind::Text, From::Key("type"));
const FAMILY: Own = (msg!("Family"), Kind::Text, From::Key("family"));
const LEVEL: Own = ("Level", Kind::Text, From::Level);
const AREA: Own = (msg!("Area"), Kind::Area, From::Key("area_m2"));
const OPENINGS_AREA: Own = (msg!("Openings Area"), Kind::Area, From::Key("openings_area_m2"));
const OPENING_AREA: Own = (msg!("Opening Area"), Kind::Area, From::FamilyArea(crate::family::OPENING_AREA));
const PLAN_AREA: Own = (msg!("Plan Area"), Kind::Area, From::Key("plan_area_m2"));
const WIDTH: Own = ("Width", Kind::Length, From::Key("width"));
const HEIGHT: Own = ("Height", Kind::Length, From::Key("height"));
const LENGTH: Own = ("Length", Kind::Length, From::Key("length"));
/// A pipe's, duct's, tray's or conduit's line from joint to joint, where `Length` is between its fittings' connectors.
const CENTRE_LINE_LENGTH: Own = (msg!("Centre Line Length"), Kind::Length, From::Key("centre_line_length"));
/// A pipe's or duct's type's insulation.
const INSULATION_THICKNESS: Own = (ui_msg!("Insulation Thickness"), Kind::Length, From::Key("insulation_thickness"));
const INSULATION_MATERIAL: Own = (ui_msg!("Insulation Material"), Kind::Text, From::Key("insulation_material"));
/// A fitting's (`routing::fitting::described`): its part, its size, its angle and its carrier.
const FITTING: &[Own] = &[
    ID,
    FAMILY,
    TYPE,
    LEVEL,
    (msg!("Part"), Kind::Text, From::Key("part")),
    (msg!("Size"), Kind::Text, From::Key("size")),
    (msg!("Angle"), Kind::Number, From::Key("angle")),
    SYSTEM,
    (msg!("Carrier"), Kind::Text, From::Key("carrier")),
    COUNT,
    PHASE_CREATED,
    PHASE_DEMOLISHED,
    DESIGN_OPTION,
];
/// What an irrigation element is in, by its zone's name.
const ZONE: Own = (msg!("Zone"), Kind::Text, From::Key("zone"));
const SPRINKLERS: Own = (msg!("Sprinklers"), Kind::Number, From::Key("sprinklers"));
const FLOW: Own = (msg!("Flow"), Kind::Number, From::Key("flow_l_min"));
const PRECIPITATION: Own = (msg!("Precipitation Rate"), Kind::Number, From::Key("precip_mm_h"));
const VALVE_BOX: Own = (msg!("Valve Box"), Kind::Number, From::Key("box"));
const MASTER_VALVE: Own = (msg!("Master Valve"), Kind::Number, From::Key("master"));
const THICKNESS: Own = ("Thickness", Kind::Length, From::Key("thickness"));
const DEPTH: Own = ("Depth", Kind::Length, From::Key("depth"));
const SYSTEM: Own = (ui_msg!("System"), Kind::Text, From::Key("system"));
const OFFSET: Own = (msg!("Offset"), Kind::Length, From::Key("offset"));
const MARK: Own = ("Mark", Kind::Text, From::Key("mark"));
const OPERATION: Own = (msg!("Operation"), Kind::Text, From::Operation);
const NAME: Own = ("Name", Kind::Text, From::Key("name"));
const HOST: Own = ("Wall", Kind::Number, From::Ref("host"));
const HOST_WALL: Own = ("Wall", Kind::Number, From::Key("host"));
const COUNT: Own = (msg!("Count"), Kind::Number, From::Count);
const PHASE_CREATED: Own = ("Phase Created", Kind::Text, From::Param);
const PHASE_DEMOLISHED: Own = ("Phase Demolished", Kind::Text, From::Param);
const DESIGN_OPTION: Own = ("Design Option", Kind::Text, From::Param);
// A steel member's take-off: its section's name, its area (cm²), its weight per metre (kg/m) and its weight (kg).
const PROFILE: Own = (msg!("Profile"), Kind::Text, From::Key("profile"));
const SECTION_AREA: Own = (msg!("Section Area"), Kind::Number, From::Key("section_area_cm2"));
const WEIGHT_PER_METRE: Own = (msg!("Weight per Metre"), Kind::Number, From::Key("weight_kg_m"));
const WEIGHT: Own = (msg!("Weight"), Kind::Number, From::Key("weight_kg"));

/// The room a component stands in (`room_number`, `room_name` in its JSON), as Revit's Room: Number and Room: Name.
const ROOM_NUMBER: Own = (msg!("Room Number"), Kind::Text, From::Key("room_number"));
const ROOM_NAME: Own = (msg!("Room Name"), Kind::Text, From::Key("room_name"));
const VOLUME: Own = (msg!("Volume"), Kind::Volume, From::Key("volume_m3"));
/// A graded toposolid's earthworks against the ground it was graded from (`site::cutfill`).
const CUT: Own = (msg!("Cut"), Kind::Volume, From::Key("cut_m3"));
const FILL: Own = (msg!("Fill"), Kind::Volume, From::Key("fill_m3"));
const NET_CUT_FILL: Own = (msg!("Net Cut/Fill"), Kind::Volume, From::Key("net_cut_fill_m3"));
/// The formwork a member needs (`quantities`), in m², the weight of the bars it hosts, kg, and that over its volume, kg/m³.
const FORMWORK: Own = (msg!("Formwork Area"), Kind::Area, From::Key("formwork_m2"));
const REBAR_WEIGHT: Own = (msg!("Rebar Weight"), Kind::Number, From::Key("rebar_kg"));
const REBAR_RATIO: Own = (msg!("Rebar Ratio"), Kind::Number, From::Key("rebar_ratio"));
/// Where it stands in the active location's shared coordinates: its point, at its base.
const SHARED_EAST: Own = (msg!("Shared East"), Kind::Length, From::Key("shared_east"));
const SHARED_NORTH: Own = (msg!("Shared North"), Kind::Length, From::Key("shared_north"));
const SHARED_ELEVATION: Own = (msg!("Shared Elevation"), Kind::Length, From::Key("shared_elevation"));

/// A multi-category schedule's category: a row for each element of the categories it lists (`Schedule::categories`),
/// or of every built one (`built`) where it lists none.
pub const MULTI: &str = "multicategory";

/// The fields a multi-category schedule's categories share, and how many it shows unless it chooses.
const SHARED: (&str, usize, &[Own]) = (
    MULTI,
    11,
    &[
        (msg!("Category"), Kind::Text, From::Category),
        FAMILY,
        TYPE,
        LEVEL,
        COUNT,
        ("Width", Kind::Length, From::Shared),
        ("Height", Kind::Length, From::Shared),
        ("Length", Kind::Length, From::Shared),
        ("Thickness", Kind::Length, From::Shared),
        (msg!("Area"), Kind::Area, From::Shared),
        OPENINGS_AREA,
        (msg!("Material"), Kind::Text, From::Material),
        ID,
        MARK,
        NAME,
        PHASE_CREATED,
        PHASE_DEMOLISHED,
        DESIGN_OPTION,
        VOLUME,
        FORMWORK,
        REBAR_WEIGHT,
        REBAR_RATIO,
    ],
);

/// Each category's own fields, and how many of them, from the first, its schedule shows unless it
/// chooses.
const OWN: &[(&str, usize, &[Own])] = &[
    ("propertyline", 4, &[NAME, LEVEL, AREA, (msg!("Perimeter"), Kind::Length, From::Metres("perimeter_m")), COUNT]),
    (
        "room",
        5,
        &[
            (msg!("Number"), Kind::Text, From::Key("number")),
            NAME,
            LEVEL,
            AREA,
            (msg!("Perimeter"), Kind::Length, From::Metres("perimeter_m")),
            COUNT,
            (msg!("Unbounded Height"), Kind::Length, From::Key("unbounded_height")),
            VOLUME,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "door",
        6,
        &[MARK, TYPE, WIDTH, HEIGHT, LEVEL, HOST, OPENING_AREA, FAMILY, OPERATION, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "window",
        7,
        &[
            MARK,
            TYPE,
            WIDTH,
            HEIGHT,
            (msg!("Sill"), Kind::Length, From::Key("sill")),
            LEVEL,
            HOST,
            OPENING_AREA,
            FAMILY,
            OPERATION,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "wall",
        6,
        &[ID, TYPE, LEVEL, LENGTH, HEIGHT, THICKNESS, AREA, OPENINGS_AREA, VOLUME, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    // A curtain wall's parts have no ids of their own: `host` is its wall, what picking a row selects.
    ("curtainpanel", 5, &[TYPE, WIDTH, HEIGHT, AREA, HOST_WALL, THICKNESS, COUNT]),
    ("mullion", 3, &[TYPE, LENGTH, HOST_WALL, COUNT]),
    (
        "floor",
        5,
        &[
            ID,
            TYPE,
            LEVEL,
            AREA,
            THICKNESS,
            PLAN_AREA,
            OPENINGS_AREA,
            OFFSET,
            COUNT,
            (ui_msg!("Structural"), Kind::YesNo, From::Flag("structural")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "hardscape",
        5,
        &[
            ID,
            TYPE,
            LEVEL,
            AREA,
            THICKNESS,
            PLAN_AREA,
            OPENINGS_AREA,
            OFFSET,
            COUNT,
            (ui_msg!("Structural"), Kind::YesNo, From::Flag("structural")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "ceiling",
        5,
        &[ID, TYPE, LEVEL, OFFSET, AREA, THICKNESS, OPENINGS_AREA, VOLUME, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "toposolid",
        5,
        &[
            NAME,
            LEVEL,
            AREA,
            VOLUME,
            THICKNESS,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            CUT,
            FILL,
            NET_CUT_FILL,
            (msg!("Path Length"), Kind::Length, From::Metres("path_m")),
            (msg!("Curb Length"), Kind::Length, From::Metres("curb_m")),
        ],
    ),
    (
        "toposurface",
        4,
        &[NAME, AREA, (msg!("Points"), Kind::Number, From::Key("points")), (msg!("Source"), Kind::Text, From::Key("source")), COUNT],
    ),
    (
        "roof",
        4,
        &[
            ID,
            TYPE,
            LEVEL,
            (msg!("Slope"), Kind::Number, From::Key("slope")),
            THICKNESS,
            PLAN_AREA,
            AREA,
            OPENINGS_AREA,
            VOLUME,
            OFFSET,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "column",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            WIDTH,
            ("Depth", Kind::Length, From::Key("depth")),
            HEIGHT,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "structuralcolumn",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            WIDTH,
            DEPTH,
            HEIGHT,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            PROFILE,
            SECTION_AREA,
            WEIGHT_PER_METRE,
            WEIGHT,
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "footing",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            WIDTH,
            DEPTH,
            ("Thickness", Kind::Length, From::Key("height")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "beam",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            LENGTH,
            WIDTH,
            DEPTH,
            SYSTEM,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            PROFILE,
            SECTION_AREA,
            WEIGHT_PER_METRE,
            WEIGHT,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "rebar",
        7,
        &[
            ID,
            LEVEL,
            ("Grade", Kind::Text, From::Key("grade")),
            ("Diameter", Kind::Length, From::Key("diameter")),
            LENGTH,
            COUNT,
            (msg!("Weight"), Kind::Number, From::Key("weight_kg")),
            (msg!("Host"), Kind::Number, From::Ref("host")),
            ("Layer", Kind::Text, From::Key("layer")),
            MARK,
            (msg!("Host Mark"), Kind::Text, From::Key("host_mark")),
            (msg!("Shape"), Kind::Text, From::Key("shape_label")),
        ],
    ),
    (
        "stripfooting",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            LENGTH,
            WIDTH,
            DEPTH,
            SYSTEM,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            VOLUME,
            FORMWORK,
            REBAR_WEIGHT,
            REBAR_RATIO,
        ],
    ),
    (
        "pipe",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            CENTRE_LINE_LENGTH,
            INSULATION_THICKNESS,
            INSULATION_MATERIAL,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // An irrigation pipe's: a pipe's, and what a drip line gives and how deep one that follows the ground lies.
    (
        "irrigationpipe",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            CENTRE_LINE_LENGTH,
            (msg!("Depth"), Kind::Length, From::Key("follow_depth")),
            (msg!("Drip Rate"), Kind::Number, From::Key("drip_l_h_per_m")),
            FLOW,
            SPRINKLERS,
            ZONE,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // Sprinklers and irrigation valves: components of their categories, with what the zones say of them (`crate::irrigation::zones`).
    (
        "irrigationsprinkler",
        9,
        &[
            ID,
            FAMILY,
            TYPE,
            ZONE,
            (msg!("Radius"), Kind::Length, From::Key("radius")),
            (msg!("Arc"), Kind::Number, From::Key("arc")),
            FLOW,
            PRECIPITATION,
            COUNT,
            (msg!("Pressure"), Kind::Number, From::Key("pressure_kpa")),
            LEVEL,
            ("Host", Kind::Number, From::Ref("host_element")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "irrigationvalve",
        9,
        &[
            ID,
            FAMILY,
            TYPE,
            ZONE,
            VALVE_BOX,
            MASTER_VALVE,
            SPRINKLERS,
            FLOW,
            COUNT,
            LEVEL,
            ("Host", Kind::Number, From::Ref("host_element")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // A row for each irrigation zone, its valve's (`crate::irrigation::runtime::rows`): what it feeds, wets, needs and how long it runs.
    (
        "irrigationzone",
        9,
        &[
            ZONE,
            (msg!("Valve"), Kind::Number, From::Key("valve")),
            SPRINKLERS,
            (msg!("Drip Length"), Kind::Length, From::Key("drip_mm")),
            FLOW,
            AREA,
            PRECIPITATION,
            (msg!("Water per Week"), Kind::Number, From::Key("need_mm_week")),
            (msg!("Run Time per Week"), Kind::Number, From::Key("minutes_week")),
            (msg!("Water Need Total"), Kind::Number, From::Key("litres_week")),
            VALVE_BOX,
            MASTER_VALVE,
            (msg!("Source"), Kind::Number, From::Key("source")),
            (msg!("Plants"), Kind::Number, From::Key("plants")),
            LEVEL,
            COUNT,
        ],
    ),
    (
        "conduit",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            CENTRE_LINE_LENGTH,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "cabletray",
        7,
        &[ID, TYPE, LEVEL, SYSTEM, LENGTH, WIDTH, DEPTH, COUNT, CENTRE_LINE_LENGTH, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "duct",
        7,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            WIDTH,
            DEPTH,
            COUNT,
            CENTRE_LINE_LENGTH,
            INSULATION_THICKNESS,
            INSULATION_MATERIAL,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // The fittings of each carrier, as Revit schedules Pipe Fittings apart from Duct Fittings: components of the carrier's
    // fitting category, by their family's.
    ("pipefitting", 9, FITTING),
    ("ductfitting", 9, FITTING),
    ("cabletrayfitting", 9, FITTING),
    ("conduitfitting", 9, FITTING),
    (
        "cable",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    ("downconductor", 7, &[ID, TYPE, LEVEL, SYSTEM, LENGTH, WIDTH, DEPTH, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    ("groundconductor", 7, &[ID, TYPE, LEVEL, SYSTEM, LENGTH, WIDTH, DEPTH, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    ("curb", 7, &[ID, TYPE, LEVEL, LENGTH, WIDTH, DEPTH, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION]),
    (
        "wire",
        6,
        &[
            ID,
            TYPE,
            LEVEL,
            SYSTEM,
            LENGTH,
            ("Diameter", Kind::Length, From::Key("width")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "circuit",
        6,
        &[
            ("Number", Kind::Number, From::Key("number")),
            NAME,
            ("Panel", Kind::Number, From::Ref("panel")),
            ("Rating", Kind::Number, From::Key("rating_a")),
            ("Poles", Kind::Number, From::Key("poles")),
            ("Load", Kind::Number, From::Key("installed_va")),
            ("Demand Load", Kind::Number, From::Key("demand_va")),
            ("Current", Kind::Number, From::Key("current_a")),
            ("Voltage", Kind::Number, From::Key("voltage_v")),
            ("Classification", Kind::Text, From::Key("classification")),
            COUNT,
        ],
    ),
    // What is planted (`crate::plants::schedule`): a placed plant, or the plants of one type of a planting area, with
    // the plant's values of the database beside its own.
    (
        "planting",
        6,
        &[
            (msg!("Botanical Name"), Kind::Text, From::Key("plant_botanical")),
            (msg!("Common Name"), Kind::Text, From::Key("plant_common")),
            COUNT,
            (msg!("Shown Height"), Kind::Length, From::Key("shown_height")),
            (msg!("Shown Spread"), Kind::Length, From::Key("shown_spread")),
            (msg!("Age"), Kind::Number, From::Key("age")),
            (msg!("Planted Height"), Kind::Length, From::Key("planted_height")),
            FAMILY,
            TYPE,
            LEVEL,
            (msg!("Plant Family"), Kind::Text, From::Key("plant_family")),
            (msg!("Habit"), Kind::Text, From::Key("plant_habit")),
            (msg!("Leaf Retention"), Kind::Text, From::Key("plant_leaf")),
            (msg!("Mature Height"), Kind::Length, From::Key("mature_height")),
            (msg!("Mature Spread"), Kind::Length, From::Key("mature_spread")),
            (msg!("Years to Maturity"), Kind::Number, From::Key("years_to_mature")),
            (msg!("Growth Rate"), Kind::Text, From::Key("plant_growth_rate")),
            (msg!("Water Need"), Kind::Text, From::Key("plant_water_need")),
            (msg!("Water per Week"), Kind::Number, From::Key("plant_water_mm_week")),
            // Litres a week: its plant's millimetres a week over its canopy, or over its share of a planting area.
            (msg!("Water Need Total"), Kind::Number, From::Key("water_l_week")),
            (msg!("Hardiness Zones"), Kind::Text, From::Key("plant_hardiness_zone")),
            (msg!("Minimum Temperature"), Kind::Number, From::Key("plant_min_temp_c")),
            (msg!("Light"), Kind::Text, From::Key("plant_light")),
            (msg!("Soil"), Kind::Text, From::Key("plant_soil")),
            (msg!("Soil pH"), Kind::Text, From::Key("plant_ph")),
            (msg!("Foliage Colour"), Kind::Text, From::Key("plant_foliage_color")),
            (msg!("Flower Colour"), Kind::Text, From::Key("plant_flower_color")),
            (msg!("Bloom Months"), Kind::Text, From::Key("plant_bloom")),
            (msg!("Uses"), Kind::Text, From::Key("plant_uses")),
            (msg!("Native Regions"), Kind::Text, From::Key("plant_native")),
            (msg!("Toxic to Pets"), Kind::Text, From::Key("plant_toxic_pets")),
            (msg!("Invasive In"), Kind::Text, From::Key("plant_invasive")),
            (msg!("Database Source"), Kind::Text, From::Key("plant_source")),
            // A planting area's: the ground its plants of this type take, their share of its plants, and how thick they stand.
            AREA,
            (msg!("Share"), Kind::Number, From::Key("share")),
            (msg!("Density"), Kind::Number, From::Key("density")),
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            ("Host", Kind::Number, From::Ref("host_element")),
        ],
    ),
    (
        "component",
        4,
        &[
            FAMILY,
            TYPE,
            LEVEL,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
            ROOM_NUMBER,
            ROOM_NAME,
            // Its height over its level (its Schedule Level, for one on a plane), what it is on, and how far off that.
            ("Elevation from Level", Kind::Length, From::Key("offset")),
            ("Work Plane", Kind::Text, From::Key("work_plane")),
            ("Offset from Host", Kind::Length, From::Key("offset_from_host")),
            ("Host", Kind::Number, From::Ref("host_element")),
            // A distribution board's, by the names of Revit's parameters.
            ("Distribution System", Kind::Text, From::Key("distribution_system")),
            ("Mains", Kind::Number, From::Key("mains")),
            ("Max #1 Pole Breakers", Kind::Number, From::Key("slots")),
            ("Supply From", Kind::Number, From::Ref("supply_from")),
            SHARED_EAST,
            SHARED_NORTH,
            SHARED_ELEVATION,
        ],
    ),
    (
        "stair",
        7,
        &[
            ID,
            LEVEL,
            WIDTH,
            HEIGHT,
            (msg!("Risers"), Kind::Number, From::Key("risers")),
            (msg!("Riser Height"), Kind::Length, From::Key("riser_height")),
            (msg!("Tread"), Kind::Length, From::Key("tread")),
            LENGTH,
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "ramp",
        6,
        &[
            ID,
            LEVEL,
            WIDTH,
            HEIGHT,
            LENGTH,
            ("Slope", Kind::Number, From::Key("slope")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "railing",
        5,
        &[ID, TYPE, LEVEL, ("Length", Kind::Length, From::PathLength), HEIGHT, COUNT, PHASE_CREATED, PHASE_DEMOLISHED, DESIGN_OPTION],
    ),
    (
        "mass",
        5,
        &[
            NAME,
            LEVEL,
            HEIGHT,
            AREA,
            VOLUME,
            (msg!("Gross Floor Area"), Kind::Area, From::Key("gross_floor_area_m2")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    // A row for each level a mass crosses (`sources`): its floor area there, and the volume from there up to the next.
    (
        "massfloor",
        5,
        &[("Mass", Kind::Text, From::Key("mass")), LEVEL, AREA, ("Perimeter", Kind::Length, From::Metres("perimeter_m")), VOLUME, COUNT],
    ),
    // A row for each member of each framed wall, floor and roof (`sources`): grouped by Role, Section and Length with Count,
    // the cut list.
    (
        "framingmember",
        10,
        &[
            (msg!("Host"), Kind::Number, From::Ref("host")),
            (msg!("Host Type"), Kind::Text, From::Key("host_type")),
            (msg!("Framing Type"), Kind::Text, From::Key("framing_type")),
            (msg!("Role"), Kind::Text, From::Key("role")),
            (msg!("Section"), Kind::Text, From::Key("section")),
            LENGTH,
            (msg!("Stock Length"), Kind::Length, From::Key("stock")),
            LEVEL,
            (msg!("Key"), Kind::Text, From::Key("key")),
            COUNT,
            PHASE_CREATED,
            PHASE_DEMOLISHED,
            DESIGN_OPTION,
        ],
    ),
    (
        "structuralframing",
        10,
        &[
            (msg!("Host"), Kind::Number, From::Ref("host")),
            (msg!("Host Type"), Kind::Text, From::Key("host_type")),
            SYSTEM,
            (msg!("Role"), Kind::Text, From::Key("role")),
            (msg!("Section"), Kind::Text, From::Key("section")),
            LENGTH,
            (msg!("Volume"), Kind::Number, From::Key("volume_m3")),
            (msg!("Mass"), Kind::Number, From::Key("mass_kg")),
            (msg!("Key"), Kind::Text, From::Key("key")),
            LEVEL,
            COUNT,
        ],
    ),
    ("level", 2, &[("Elevation", Kind::Length, From::Key("elevation_shown")), NAME, COUNT]),
    ("sheet", 2, &[("Number", Kind::Text, From::Key("number")), NAME]),
];

/// The fields of what schedules aren't of: annotation and views, what Filter on a selection goes by
/// (`selection::common`) and a tag may show. Each one's count is 0: no schedule shows them.
const MORE: &[(&str, usize, &[Own])] = &[
    ("line", 0, &[("Line Style", Kind::Text, From::Key("style")), LENGTH]),
    ("region", 0, &[TYPE, ("Line Style", Kind::Text, From::Key("line_style"))]),
    ("detailgroup", 0, &[TYPE]),
    ("repeatingdetail", 0, &[TYPE, LENGTH]),
    ("text", 0, &[("Text", Kind::Text, From::Key("text"))]),
    ("tag", 0, &[("Text", Kind::Text, From::Key("text"))]),
    ("dimension", 0, &[("Kind", Kind::Text, From::Key("kind"))]),
    ("grid", 0, &[NAME]),
    ("section", 0, &[NAME]),
    ("elevation", 0, &[NAME]),
    ("viewport", 0, &[(ui_msg!("Title"), Kind::Text, From::Key("title"))]),
];

/// The categories schedules are of, as `OWN` lists them.
pub fn categories() -> Vec<&'static str> {
    OWN.iter().map(|(c, _, _)| *c).collect()
}

/// Every category with fields: schedules' own, then what schedules aren't of (`MORE`).
pub fn all_categories() -> Vec<&'static str> {
    categories().into_iter().chain(MORE.iter().map(|(c, _, _)| *c)).collect()
}

/// The categories a multi-category schedule lists where it names none: what's built, not rooms, levels, masses
/// and sheets.
pub fn built() -> Vec<&'static str> {
    categories()
        .into_iter()
        .filter(|c| {
            !matches!(
                *c,
                "room" | "level" | "mass" | "massfloor" | "framingmember" | "propertyline" | "planting" | "irrigationzone" | "sheet"
            )
        })
        .collect()
}

/// The categories multi-category schedule `sc` lists, as elements name theirs.
pub fn listed(sc: &Schedule) -> Vec<String> {
    if sc.categories.is_empty() {
        built().into_iter().map(String::from).collect()
    } else {
        sc.categories.iter().map(|c| category(c)).collect()
    }
}

fn own(cat: &str) -> (usize, &'static [Own]) {
    OWN.iter().chain(MORE).chain(std::iter::once(&SHARED)).find(|(c, _, _)| *c == cat).map_or((0, &[][..]), |(_, n, f)| (*n, *f))
}

/// Whether `name` is one of category `cat`'s own fields.
pub fn own_field(cat: &str, name: &str) -> bool {
    own(cat).1.iter().any(|(n, _, _)| *n == name)
}

/// Category `cat`'s fields, each once, with what it holds: its own, then the project parameters
/// for it and, for components, the parameters of the model's families.
pub fn fields(m: &Model, cat: &str) -> Vec<(String, Kind)> {
    let mut out: Vec<(String, Kind)> = own(cat).1.iter().map(|(n, k, _)| (n.to_string(), *k)).collect();
    let mut seen: BTreeSet<String> = out.iter().map(|(n, _)| n.clone()).collect();
    let mut add = |n: &str, k: Kind| {
        if seen.insert(n.to_string()) {
            out.push((n.to_string(), k));
        }
    };
    for (n, p) in m.parameters.iter().filter(|(_, p)| p.categories.iter().any(|c| c == cat)) {
        add(
            n,
            match p.kind {
                ParameterKind::Text => Kind::Text,
                ParameterKind::Number | ParameterKind::Integer | ParameterKind::Angle => Kind::Number,
                ParameterKind::Volume => Kind::Volume,
                ParameterKind::Length => Kind::Length,
                ParameterKind::Area => Kind::Area,
                ParameterKind::YesNo => Kind::YesNo,
            },
        );
    }
    if cat == "component" {
        for p in m.families.values().flat_map(|f| &f.parameters) {
            add(
                &p.name,
                match p.kind {
                    family::Kind::Length => Kind::Length,
                    family::Kind::Number | family::Kind::Angle | family::Kind::Integer => Kind::Number,
                    family::Kind::Volume => Kind::Volume,
                    family::Kind::Area => Kind::Area,
                    family::Kind::YesNo => Kind::YesNo,
                    family::Kind::Material | family::Kind::Text | family::Kind::Url | family::Kind::FamilyType => Kind::Text,
                },
            );
        }
        add(family::OPENING_AREA, Kind::Area);
    }
    out
}

/// Field `name` of element `id` as its category's schedule shows it (a length or an area in the project's units, a yes or no as
/// `Yes` or `No`): what a tag shows. None where the element has no such field, or no value for it.
pub fn field_text(m: &Model, id: impl crate::ids::Key, name: &str) -> Option<String> {
    field_text_with(m, id, name, &Rooms::new(m))
}

/// Field `name` of element `id`, and what it holds, as its category's schedule works it out: a
/// length in mm, an area in m², a yes or no as a boolean. None where the element has no such
/// field, or no value for it.
pub(crate) fn field_value_with(m: &Model, id: impl crate::ids::Key, name: &str, rooms: &Rooms) -> Option<(Kind, Value)> {
    let id = m.elements.id(id)?;
    let e = m.elements.get(id)?;
    let cat = e.category();
    let kind = fields(m, cat).into_iter().find(|(n, _)| n == name)?.1;
    let formulas = BTreeMap::new();
    let mut row = Row { m, e, cat, json: element_json_with(m, id, rooms), formulas: &formulas, done: BTreeMap::new() };
    match row.get(name) {
        Value::Null => None,
        v => Some((kind, v)),
    }
}

/// [`field_value_with`] as its category's schedule shows it (a length or an area in the project's
/// units, a yes or no as `Yes` or `No`): what a tag shows.
pub fn field_text_with(m: &Model, id: impl crate::ids::Key, name: &str, rooms: &Rooms) -> Option<String> {
    let (kind, v) = field_value_with(m, id, name, rooms)?;
    Some(shown_to(m.units, m.decimals, kind, &v))
}

/// The fields a schedule of category `cat` shows unless it chooses.
pub fn defaults(cat: &str) -> Vec<Field> {
    let (n, own) = own(cat);
    own.iter().take(n).map(|(name, _, _)| Field { name: name.to_string(), ..Field::default() }).collect()
}

/// Its fields: those it chose, or its category's.
fn chosen(sc: &Schedule, cat: &str) -> Vec<Field> {
    if sc.fields.is_empty() { defaults(cat) } else { sc.fields.clone() }
}

/// What `what` holds, said: `text`, `a number`…
pub(crate) fn holding(k: Kind) -> &'static str {
    match k {
        Kind::Text => "text",
        Kind::Number => "a number",
        Kind::Length => "a length",
        Kind::Area => "an area",
        Kind::Volume => "a volume",
        Kind::YesNo => "yes or no",
    }
}

/// Whether schedule `sc` is sound: of a category there are schedules of; its fields its category's
/// or calculated from them (each once, formulas reading numbers, none coming back to itself), its
/// totals of numbers; filtering and sorting by its fields, filters comparing what the field holds.
pub fn check(m: &Model, sc: &Schedule) -> Result<(), String> {
    if let Some(t) = &sc.takeoff {
        if category(&sc.of) != "takeoff" {
            return Err(format!("a takeoff's `of` is `takeoff`, not `{}`", sc.of));
        }
        if !sc.fields.is_empty() || !sc.filters.is_empty() || !sc.sort.is_empty() || sc.grouped {
            return Err("a takeoff has no fields, filters or sort of its own: it groups them by its `by`".to_string());
        }
        return crate::takeoff::check(m, t);
    }
    let cat = category(&sc.of);
    if own(&cat).1.is_empty() {
        return Err(format!("there's no schedule of `{}`; there are schedules of: {}, {MULTI}", sc.of, categories().join(", ")));
    }
    if cat != MULTI && !sc.categories.is_empty() {
        return Err(format!("a schedule of {cat}s lists no categories; only a multi-category one (`{MULTI}`) does"));
    }
    if sc.categories.len() > MAX_FIELDS {
        return Err(format!("it lists {} categories; a schedule lists up to {MAX_FIELDS}", sc.categories.len()));
    }
    if let Some(c) = sc
        .categories
        .iter()
        .find(|c| !categories().contains(&category(c).as_str()) || matches!(category(c).as_str(), "massfloor" | "framingmember" | "sheet"))
    {
        let there: Vec<&str> = categories().into_iter().filter(|c| !matches!(*c, "massfloor" | "framingmember" | "sheet")).collect();
        return Err(format!("`{c}` isn't a category a multi-category schedule lists; there are: {}", there.join(", ")));
    }
    if let Some((of, name)) = builtin(Some(&sc.name), None).filter(|(of, _)| *of != cat) {
        return Err(format!("`{}` is the {of}s' {name} every project has; call a schedule of {cat}s something else", sc.name));
    }
    for (what, n) in [("fields", sc.fields.len()), ("filters", sc.filters.len()), ("sort fields", sc.sort.len())] {
        if n > MAX_FIELDS {
            return Err(format!("it has {n} {what}; a schedule has up to {MAX_FIELDS}"));
        }
    }
    let available = fields(m, &cat);
    let mut kinds: BTreeMap<&str, Kind> = available.iter().map(|(n, k)| (n.as_str(), *k)).collect();
    let unknown = |n: &str| {
        let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
        format!("`{n}` isn't a field of {cat}s; there are: {}", names.join(", "))
    };
    let fields = chosen(sc, &cat);
    let mut names = BTreeSet::new();
    for f in &fields {
        if !names.insert(f.name.as_str()) {
            return Err(format!("field `{}` is in it twice", f.name));
        }
        if f.heading.as_ref().is_some_and(|h| h.chars().count() > MAX_TEXT) {
            return Err(format!("field `{}`: a heading is up to {MAX_TEXT} characters", f.name));
        }
        match &f.formula {
            None if !kinds.contains_key(f.name.as_str()) => return Err(unknown(&f.name)),
            None if f.kind.is_some() => {
                return Err(format!("field `{}`: only a calculated field says what it holds; give it a formula", f.name));
            }
            None => {}
            Some(formula) => {
                if !family::nameable(&f.name) {
                    return Err(format!(
                        "calculated field `{}`: a name starts with a letter and holds letters, digits, `_` and spaces, up to {MAX_TEXT}",
                        f.name
                    ));
                }
                if kinds.contains_key(f.name.as_str()) {
                    return Err(format!("calculated field `{}`: {cat}s have a field of that name; call it something else", f.name));
                }
                if f.kind == Some(Kind::Text) {
                    return Err(format!("calculated field `{}`: a formula comes to a number, a length, an area or yes or no", f.name));
                }
                if formula.chars().count() > MAX_FORMULA {
                    return Err(format!("calculated field `{}`: a formula is up to {MAX_FORMULA} characters", f.name));
                }
            }
        }
    }
    let formulas: BTreeMap<&str, &str> = fields.iter().filter_map(|f| Some((f.name.as_str(), f.formula.as_deref()?))).collect();
    for f in fields.iter().filter(|f| f.formula.is_some()) {
        kinds.insert(&f.name, f.kind.unwrap_or_default());
    }
    let mut depths = BTreeMap::new();
    for name in formulas.keys() {
        follow(name, &formulas, &kinds, &unknown, &mut Vec::new(), &mut depths)?;
    }
    if let Some(f) = fields
        .iter()
        .find(|f| f.total && !matches!(kinds.get(f.name.as_str()), Some(Kind::Number | Kind::Length | Kind::Area | Kind::Volume)))
    {
        let k = kinds.get(f.name.as_str()).copied().unwrap_or_default();
        return Err(format!("field `{}` holds {}; only numbers, lengths and areas total", f.name, holding(k)));
    }
    for flt in &sc.filters {
        check_filter(flt, &kinds, &unknown)?;
    }
    if let Some(s) = sc.sort.iter().find(|s| !kinds.contains_key(s.field.as_str())) {
        return Err(format!("sorting: {}", unknown(&s.field)));
    }
    Ok(())
}

/// Whether filter `flt` is sound for fields of these `kinds`: a field there is, compared as what it
/// holds can be, with a value of that kind.
fn check_filter(flt: &Filter, kinds: &BTreeMap<&str, Kind>, unknown: &dyn Fn(&str) -> String) -> Result<(), String> {
    let k = *kinds.get(flt.field.as_str()).ok_or_else(|| format!("filter: {}", unknown(&flt.field)))?;
    let who = format!("filter on `{}`", flt.field);
    let text_op = matches!(flt.op, Op::Contains | Op::NotContains | Op::BeginsWith | Op::NotBeginsWith | Op::EndsWith | Op::NotEndsWith);
    if text_op && k != Kind::Text {
        return Err(format!("{who}: it holds {}, and only text contains, begins or ends", holding(k)));
    }
    if k == Kind::YesNo && !matches!(flt.op, Op::Equals | Op::NotEquals | Op::HasValue | Op::HasNoValue) {
        return Err(format!("{who}: yes or no only equals or doesn't"));
    }
    let fits = match (flt.op, k, &flt.value) {
        // Read by none, it's still small.
        (Op::HasValue | Op::HasNoValue, _, v) => match v {
            Value::Null | Value::Bool(_) => true,
            Value::String(s) => s.chars().count() <= MAX_TEXT,
            v => v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD),
        },
        (_, Kind::Text, Value::String(s)) => s.chars().count() <= MAX_TEXT,
        (_, Kind::YesNo, Value::Bool(_)) => true,
        (_, Kind::Number | Kind::Length | Kind::Area | Kind::Volume, v) => {
            v.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD)
        }
        _ => false,
    };
    if !fits {
        let unit = match k {
            Kind::Length => " (mm)",
            Kind::Area => " (m²)",
            Kind::Volume => " (m³)",
            _ => "",
        };
        return Err(format!("{who}: it compares {}{unit}, not {}", holding(k), flt.value));
    }
    Ok(())
}

/// Whether `rules` are sound for the elements of each category in `cats`: filters on fields every
/// one of them has.
pub fn check_rules(m: &Model, cats: &[String], rules: &[Filter]) -> Result<(), String> {
    if rules.len() > MAX_FIELDS {
        return Err(format!("it has {} rules; a filter has up to {MAX_FIELDS}", rules.len()));
    }
    for cat in cats {
        let available = fields(m, cat);
        let kinds: BTreeMap<&str, Kind> = available.iter().map(|(n, k)| (n.as_str(), *k)).collect();
        let unknown = |n: &str| {
            let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
            format!("`{n}` isn't a field of {cat}s; there are: {}", names.join(", "))
        };
        for flt in rules {
            check_filter(flt, &kinds, &unknown)?;
        }
    }
    Ok(())
}

/// The elements of categories `cats` that hold every one of `rules`.
pub fn picks(m: &Model, cats: &[String], rules: &[Filter]) -> BTreeSet<Id> {
    let kinds: BTreeMap<&str, BTreeMap<String, Kind>> = cats.iter().map(|c| (c.as_str(), fields(m, c).into_iter().collect())).collect();
    let formulas = BTreeMap::new();
    let mut out = BTreeSet::new();
    let rooms = Rooms::new(m);
    for (&id, e) in &m.elements {
        let Some(of) = kinds.get(e.category()) else { continue };
        let mut row = Row { m, e, cat: e.category(), json: element_json_with(m, id, &rooms), formulas: &formulas, done: BTreeMap::new() };
        if rules.iter().all(|f| keeps(f, &row.get(&f.field), of.get(&f.field).copied(), m.units)) {
            out.insert(id);
        }
    }
    out
}

/// Calculated field `name`'s formula, and those of the calculated fields it reads, each reading
/// fields there are and holding numbers, none coming back to itself, nor in a row of more than
/// `MAX_CHAIN`; `path`, the formulas being followed; `depths`, each one followed's longest row of
/// formulas from it (itself among them), whichever order they come in.
fn follow<'a>(
    name: &str,
    formulas: &BTreeMap<&'a str, &'a str>,
    kinds: &BTreeMap<&str, Kind>,
    unknown: &dyn Fn(&str) -> String,
    path: &mut Vec<&'a str>,
    depths: &mut BTreeMap<&'a str, usize>,
) -> Result<usize, String> {
    let Some((&name, formula)) = formulas.get_key_value(name) else { return Ok(0) };
    let too_deep = || format!("calculated field `{name}` reads formulas reading more than {} others in a row", family::MAX_CHAIN);
    if let Some(&d) = depths.get(name) {
        return if path.len() + d > family::MAX_CHAIN { Err(too_deep()) } else { Ok(d) };
    }
    if path.contains(&name) {
        return Err(format!("calculated field `{name}`'s formula comes back to itself"));
    }
    if path.len() >= family::MAX_CHAIN {
        return Err(too_deep());
    }
    let who = format!("calculated field `{name}`");
    path.push(name);
    let mut below = 0;
    for n in family::names(formula).map_err(|e| format!("{who}: {e}"))? {
        match kinds.get(n.as_str()) {
            None => return Err(format!("{who}: {}", unknown(&n))),
            Some(Kind::Text) => return Err(format!("{who}: `{n}` is text, and a formula reads numbers")),
            Some(_) => below = below.max(follow(&n, formulas, kinds, unknown, path, depths)?),
        }
    }
    path.pop();
    if path.len() + below + 1 > family::MAX_CHAIN {
        return Err(too_deep());
    }
    depths.insert(name, below + 1);
    Ok(below + 1)
}

/// An element's values, as a row of a schedule works them out: its category's fields' from its
/// JSON, and calculated ones' from their formulas.
struct Row<'a> {
    m: &'a Model,
    e: &'a Element,
    /// The category of the schedule it is a row of: `e`'s, but for a mass floor, which is a row of a mass.
    cat: &'a str,
    json: Value,
    formulas: &'a BTreeMap<&'a str, (&'a str, Kind)>,
    done: BTreeMap<String, Value>,
}

impl Row<'_> {
    /// Field `name`'s value; `null` where it has none.
    fn get(&mut self, name: &str) -> Value {
        self.value(name, &mut Vec::new())
    }

    fn value(&mut self, name: &str, path: &mut Vec<String>) -> Value {
        if let Some(v) = self.done.get(name) {
            return v.clone();
        }
        let formulas = self.formulas;
        let v = match formulas.get(name) {
            // Read at check; here, a field with no value leaves it with none.
            Some(_) if path.iter().any(|p| p == name) || path.len() >= family::MAX_CHAIN => Value::Null,
            Some(&(formula, kind)) => {
                path.push(name.to_string());
                let x = family::eval(formula, &mut |n: &str| match self.value(n, path) {
                    Value::Bool(b) => Ok(if b { 1.0 } else { 0.0 }),
                    v => v.as_f64().ok_or_else(|| format!("`{n}` has no number")),
                });
                path.pop();
                match (x, kind) {
                    (Ok(x), Kind::YesNo) => Value::Bool(x != 0.0),
                    (Ok(x), _) => serde_json::json!(fine(x)),
                    (Err(_), _) => Value::Null,
                }
            }
            None => self.field(name),
        };
        self.done.insert(name.to_string(), v.clone());
        v
    }

    /// One of its category's fields: its own, a project parameter's, or its family's.
    fn field(&self, name: &str) -> Value {
        self.field_of(self.cat, name)
    }

    /// One of category `cat`'s fields, of its element.
    fn field_of(&self, cat: &str, name: &str) -> Value {
        let (m, j) = (self.m, &self.json);
        if let Some((_, kind, from)) = own(cat).1.iter().find(|(n, _, _)| *n == name) {
            let number = |v: Option<&Value>| v.and_then(Value::as_f64).unwrap_or(0.0);
            return match *from {
                From::Key(k) if matches!(kind, Kind::Text) => match j.get(k) {
                    Some(Value::String(s)) if s.is_empty() => Value::Null,
                    Some(v) => v.clone(),
                    None => Value::Null,
                },
                // What the irrigation can't work out is blank, not none of it.
                From::Key(k) if cat.starts_with("irrigation") && j.get(k).is_none_or(Value::is_null) => Value::Null,
                From::Key(k) => serde_json::json!(number(j.get(k))),
                From::Ref(k) => {
                    let to = j.get(k).and_then(|g| serde_json::from_value::<crate::model::Guid>(g.clone()).ok());
                    serde_json::json!(to.and_then(|g| m.elements.id(g)).map_or(0.0, |id| id as f64))
                }
                From::Level => j
                    .get("level")
                    .and_then(|l| serde_json::from_value::<crate::model::Guid>(l.clone()).ok())
                    .and_then(|l| m.level(l))
                    .map_or(Value::Null, |l| Value::String(l.name.clone())),
                From::Metres(k) => serde_json::json!(fine(number(j.get(k)) * 1000.0)),
                From::PathLength => {
                    let path: Vec<crate::geom::P2> = j.get("path").and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default();
                    serde_json::json!(fine(path.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>()))
                }
                // One, but for a row that stands for more: a planting area's plants of one type.
                From::Count => serde_json::json!(j.get(crate::plants::schedule::ROW_COUNT).and_then(Value::as_f64).unwrap_or(1.0)),
                From::Flag(k) => Value::Bool(j.get(k).and_then(Value::as_bool).unwrap_or(false)),
                From::Operation => j
                    .get("operation")
                    .and_then(Value::as_str)
                    .and_then(crate::model::Operation::parse)
                    .map_or(Value::Null, |op| Value::String(m.language.word(op.label()).to_string())),
                // Its parameter of that name, or its wall's for a door or window with none; a phase it holds none of
                // is the project's first.
                From::Param => match phasing::value(m, self.e, name) {
                    Some(v) if !v.is_empty() => Value::String(v.to_string()),
                    _ if name == phasing::CREATED => m.phases.first().map_or(Value::Null, |p| Value::String(p.clone())),
                    _ => Value::Null,
                },
                From::Category => Value::String(self.e.category().to_string()),
                From::Material => self.material(),
                From::FamilyArea(k) => {
                    j.get("values").and_then(|v| v.get(k)).and_then(Value::as_f64).map_or(Value::Null, |x| serde_json::json!(fine(x / 1e6)))
                }
                From::Shared => self.shared(name, *kind),
            };
        }
        // A family's own first: where a project parameter has the name too, the family's is tied to it, and is its value here.
        if let Some(p) = m.family_of(self.e).and_then(|f| f.parameters.iter().find(|p| p.name == name)) {
            let v = j.get("values").and_then(|v| v.get(name)).cloned().unwrap_or(Value::Null);
            return match (p.kind, v.as_f64()) {
                (family::Kind::YesNo, Some(x)) => Value::Bool(x != 0.0),
                // A family's areas and volumes are in mm² and mm³; schedules show m² and m³.
                (family::Kind::Area, Some(x)) => serde_json::json!(fine(x / 1e6)),
                (family::Kind::Volume, Some(x)) => serde_json::json!(fine(x / 1e9)),
                // A family type (T24) as `Family : Type`.
                (family::Kind::FamilyType, _) => match (v.get("family").and_then(Value::as_str), v.get("type").and_then(Value::as_str)) {
                    (Some(f), Some(t)) => Value::String(format!("{f} : {t}")),
                    _ => Value::Null,
                },
                (k, _) if k.text() && v.as_str() == Some("") => Value::Null,
                _ => v,
            };
        }
        // A host-cutting family's opening area is worked out with its values, not a parameter of its own.
        if matches!(cat, "component" | "door" | "window")
            && name == crate::family::OPENING_AREA
            && let Some(x) = j.get("values").and_then(|v| v.get(name)).and_then(Value::as_f64)
        {
            return serde_json::json!(fine(x / 1e6));
        }
        let cat = self.cat;
        if let Some(p) = m.parameters.get(name).filter(|p| p.categories.iter().any(|c| c == cat)) {
            return match crate::parameters::value_of(m, self.e, name, p) {
                Some(v) => v.clone(),
                // Unset, a yes or no is no, as the palette shows it.
                None if p.kind == ParameterKind::YesNo => Value::Bool(false),
                None => Value::Null,
            };
        }
        Value::Null
    }

    /// Field `name`, holding `kind`, as its element's own category has it; else an area worked out from its sizes.
    fn shared(&self, name: &str, kind: Kind) -> Value {
        let cat = self.e.category();
        if own(cat).1.iter().any(|(n, k, _)| *n == name && *k == kind) {
            return self.field_of(cat, name);
        }
        let by = |a: &str, b: &str| match (self.field_of(cat, a).as_f64(), self.field_of(cat, b).as_f64()) {
            (Some(x), Some(y)) => serde_json::json!(fine(x * y / 1e6)),
            _ => Value::Null,
        };
        match (cat, name) {
            ("wall", "Area") => by("Length", "Height"),
            ("door" | "window", "Area") => by("Width", "Height"),
            _ => Value::Null,
        }
    }

    /// What its element is made of: its type's structure layer's material, or its thickest's; a run's type's; or its
    /// family's first material parameter's value. `null` where it says none.
    fn material(&self) -> Value {
        let (m, e) = (self.m, self.e);
        let ty = self.json.get("type").and_then(Value::as_str).unwrap_or_default();
        let layers = match e.category() {
            "wall" => m.types.wall.get(ty).map(|t| &t.layers),
            "floor" | "hardscape" => m.types.floor.get(ty).map(|t| &t.layers),
            "roof" => m.types.roof.get(ty).map(|t| &t.layers),
            "ceiling" => m.types.ceiling.get(ty).map(|t| &t.layers),
            "toposolid" => m.types.toposolid.get(ty).map(|t| &t.layers),
            _ => None,
        };
        let named = |l: &&crate::model::Layer| !l.material.trim().is_empty();
        let name = match layers {
            Some(ls) => ls
                .iter()
                .filter(named)
                .find(|l| matches!(l.function, crate::model::Function::Structure))
                .or_else(|| ls.iter().filter(named).max_by(|a, b| a.thickness.total_cmp(&b.thickness)))
                .map(|l| l.material.clone()),
            None => match (m.run_type(e), e.family()) {
                (Some(t), _) => Some(t.material.clone()),
                (None, Some(_)) => m.family_of(e).and_then(|f| {
                    f.parameters
                        .iter()
                        .filter(|p| p.kind == family::Kind::Material)
                        .find_map(|p| self.json.get("values")?.get(&p.name)?.as_str().map(String::from))
                }),
                _ => None,
            },
        };
        name.filter(|n| !n.trim().is_empty()).map_or(Value::Null, Value::String)
    }
}

/// `x` to the millionth, so sums and formulas come out as written.
fn fine(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6 + 0.0;
    if r.is_finite() { r } else { x }
}

/// The schedule categories of fittings: components, each of its family's category.
const FITTING_CATEGORIES: [&str; 6] =
    ["pipefitting", "ductfitting", "cabletrayfitting", "conduitfitting", "irrigationsprinkler", "irrigationvalve"];

/// What schedule `sc` of category `cat` has a row for, each with its JSON: an element of the category, or of the categories
/// a multi-category one lists. Of mass floors, a mass at each level it crosses, with its floor area there, its perimeter
/// and the volume up to the next such level or its top.
fn sources<'a>(m: &'a Model, sc: &Schedule, cat: &str) -> Vec<(Id, &'a Element, Value)> {
    if matches!(cat, "curtainpanel" | "mullion") {
        return curtain_parts(m, cat);
    }
    if cat == MULTI {
        let cats = listed(sc);
        let rooms = Rooms::new(m);
        return m
            .elements
            .iter()
            .filter(|(_, e)| cats.iter().any(|c| c == e.category()))
            .map(|(id, e)| (*id, e, element_json_with(m, *id, &rooms)))
            .collect();
    }
    if cat == "framingmember" {
        return framing_members(m);
    }
    if cat == "planting" {
        return crate::plants::schedule::rows(m);
    }
    if cat == "irrigationzone" {
        return crate::irrigation::runtime::rows(m);
    }
    if FITTING_CATEGORIES.contains(&cat) {
        let rooms = Rooms::new(m);
        return m
            .elements
            .iter()
            .filter(|(_, e)| m.family_of(e).is_some_and(|f| f.category.graphics_category() == cat))
            .map(|(id, e)| (*id, e, element_json_with(m, *id, &rooms)))
            .collect();
    }
    if cat != "massfloor" {
        let rooms = Rooms::new(m);
        return m.elements.iter().filter(|(_, e)| e.category() == cat).map(|(id, e)| (*id, e, element_json_with(m, *id, &rooms))).collect();
    }
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let Element::Mass(ms) = e else { continue };
        for (level, z, up) in m.mass_slices(ms) {
            let outline = m.mass_outline(ms, z);
            let (area, perimeter) = (crate::geom::area(&outline).abs(), crate::geom::perimeter(&outline));
            out.push((
                id,
                e,
                serde_json::json!({
                    "id": id, "mass": ms.name, "level": level, "area_m2": crate::commands::m2(area),
                    "perimeter_m": (perimeter / 10.0).round() / 100.0, "volume_m3": (m.mass_volume(ms, z, z + up) / 1e7).round() / 100.0,
                }),
            ));
        }
    }
    out
}

/// A row for each panel or each mullion of the project's curtain walls.
fn curtain_parts<'a>(m: &'a Model, cat: &str) -> Vec<(Id, &'a Element, Value)> {
    use crate::curtain::{self, Address, PartKind};
    let kind = if cat == "mullion" { PartKind::Mullion } else { PartKind::Panel };
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let Element::Wall(w) = e else { continue };
        if curtain::pattern(m, w).is_none() {
            continue;
        }
        let laid = curtain::layout(m, w);
        for p in &laid.parts {
            let Some(s) = laid.shapes.get(p.shape as usize).filter(|s| s.kind == kind) else { continue };
            let [along, up, across] = s.size;
            let json = match kind {
                PartKind::Panel => serde_json::json!({
                    "id": id, "host": id, "type": s.type_name, "width": along, "height": up, "thickness": across,
                    "area_m2": crate::commands::m2(along * up),
                }),
                PartKind::Mullion => {
                    let length = if matches!(p.address, Address::Vertical { .. } | Address::Corner { .. }) { up } else { along };
                    serde_json::json!({"id": id, "host": id, "type": s.type_name, "length": length})
                }
            };
            out.push((id, e, json));
        }
    }
    out
}

/// [`table`], kept with the model for the state its elements are in: what a view asks of it on every repaint. `view` names
/// the schedule `sc` is: the element's id, or `None` for a schedule every project has. A command's copy of the model makes
/// the table again.
pub fn table_kept(m: &Model, view: Option<Id>, sc: &Schedule) -> Result<Arc<Table>, String> {
    // A takeoff reads the materials' densities and the types' layers, which an edit to them doesn't reach through the
    // elements' state the cache is kept by: it is worked out each time.
    if let Some(t) = &sc.takeoff {
        return crate::takeoff::table(m, t).map(Arc::new);
    }
    let key = match view {
        Some(id) => TableKey::Element(m.guid(id)),
        None => TableKey::Builtin(sc.of.clone()),
    };
    m.derived.kept_table(&m.elements, key, || table(m, sc))
}

/// A row for each member of each framed wall, floor and roof, each its host's: what the member is, its section as sawn (`38 x 89`,
/// a header of two plies `2 x 38 x 184`, in mm whatever the project's units), its cut length to the millimetre and the stock
/// length it is cut from (0 where it is longer than all of them).
fn framing_members(m: &Model) -> Vec<(Id, &Element, Value)> {
    // To the millimetre, as the cut list has them: a header cut to fit is 153.4567 deep.
    let number = |x: f64| format!("{:.0}", x.round());
    let mut out = Vec::new();
    for (&id, e) in &m.elements {
        let (type_name, level) = match e {
            Element::Wall(w) if m.wall_framing(w).is_some() => (&w.type_name, w.level),
            Element::Floor(f) if m.floor_framing(f).is_some() => (&f.type_name, f.level),
            Element::Roof(r) if m.roof_framing(r).is_some() => (&r.type_name, r.level),
            _ => continue,
        };
        let Ok(Some(f)) = crate::framing::of(m, id) else { continue };
        for member in &f.members {
            let [t, d] = member.section;
            let section = match member.plies {
                1 => format!("{} x {}", number(t), number(d)),
                n => format!("{n} x {} x {}", number(t), number(d)),
            };
            let length = member.length.round();
            out.push((
                id,
                e,
                serde_json::json!({
                    "id": id, "host": f.host, "host_type": type_name, "framing_type": f.type_name, "role": member.role.name(),
                    "section": section, "length": length, "stock": crate::framing::stock(member.length, &f.stock), "level": level,
                    "key": member.key,
                }),
            ));
        }
    }
    out
}

/// Schedule `sc`'s table: a column for each of its fields, a row for each element its filters keep,
/// sorted by its sort fields (by its first column unless it says; a phase field in the project's
/// order of phases) or, grouped, a row for each set of their values; its totals under them.
pub fn table(m: &Model, sc: &Schedule) -> Result<Table, String> {
    if let Some(t) = &sc.takeoff {
        return crate::takeoff::table(m, t);
    }
    let cat = category(&sc.of);
    if own(&cat).1.is_empty() {
        return Err(format!("no schedule of `{}`; there are schedules of: {}, {MULTI}", sc.of, categories().join(", ")));
    }
    let available = fields(m, &cat);
    let fields = chosen(sc, &cat);
    let formulas: BTreeMap<&str, (&str, Kind)> =
        fields.iter().filter_map(|f| Some((f.name.as_str(), (f.formula.as_deref()?, f.kind.unwrap_or_default())))).collect();
    let columns: Vec<Column> = fields
        .iter()
        .map(|f| Column {
            heading: f.heading.clone().unwrap_or_else(|| f.name.clone()),
            kind: match f.formula {
                Some(_) => f.kind.unwrap_or_default(),
                None => available.iter().find(|(n, _)| *n == f.name).map_or(Kind::Text, |(_, k)| *k),
            },
        })
        .collect();
    let kind_of = |n: &str| formulas.get(n).map(|(_, k)| *k).or_else(|| available.iter().find(|(a, _)| a == n).map(|(_, k)| *k));
    let sort: Vec<(&str, bool)> = match (sc.sort.is_empty(), sc.grouped, fields.first()) {
        // A framing schedule grouped with no sort fields is the cut list: one row per role, section and length.
        (true, true, Some(_)) if cat == "structuralframing" => {
            vec![("Role", false), ("Section", false), ("Length", false)]
        }
        (true, false, Some(first)) => vec![(first.name.as_str(), false)],
        _ => sc.sort.iter().map(|s| (s.field.as_str(), s.descending)).collect(),
    };
    // Each element its filters keep: its cells, its sort fields' values, and itself.
    let mut rows: Vec<(Vec<Value>, Vec<Value>, Id)> = Vec::new();
    for (id, e, json) in sources(m, sc, &cat) {
        let mut row = Row { m, e, cat: &cat, json, formulas: &formulas, done: BTreeMap::new() };
        if sc.filters.iter().all(|f| keeps(f, &row.get(&f.field), kind_of(&f.field), m.units)) {
            let cells = fields.iter().map(|f| row.get(&f.name)).collect();
            rows.push((cells, sort.iter().map(|(n, _)| sorts_as(m, &cat, n, row.get(n))).collect(), id));
        }
    }
    rows.sort_by(|(_, a, _), (_, b, _)| {
        for ((_, down), (x, y)) in sort.iter().zip(a.iter().zip(b)) {
            let o = natural(x, y);
            if o != Ordering::Equal {
                return if *down { o.reverse() } else { o };
            }
        }
        Ordering::Equal
    });
    let summed = |f: &Field| f.total || (f.formula.is_none() && f.name == "Count");
    let totals = fields.iter().any(|f| f.total).then(|| {
        fields.iter().enumerate().map(|(i, f)| if f.total { sum(rows.iter().map(|(cells, ..)| &cells[i])) } else { Value::Null }).collect()
    });
    let (rows, ids) = if sc.grouped {
        let mut groups: Vec<(Vec<Vec<Value>>, Vec<Id>)> = Vec::new();
        let mut last: Option<&Vec<Value>> = None;
        for (cells, keys, id) in &rows {
            match (groups.last_mut(), last) {
                (Some((g, ids)), Some(k)) if k.iter().zip(keys).all(|(a, b)| natural(a, b) == Ordering::Equal) => {
                    g.push(cells.clone());
                    ids.push(*id);
                }
                _ => groups.push((vec![cells.clone()], vec![*id])),
            }
            last = Some(keys);
        }
        let ids = groups.iter().map(|(_, ids)| ids.clone()).collect();
        let rows = groups
            .into_iter()
            .map(|(g, _)| {
                fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let column = g.iter().filter_map(|cells| cells.get(i));
                        if summed(f) {
                            sum(column)
                        } else {
                            let mut column = column;
                            let first = column.next().cloned().unwrap_or(Value::Null);
                            if column.all(|v| natural(v, &first) == Ordering::Equal) { first } else { Value::Null }
                        }
                    })
                    .collect()
            })
            .collect();
        (rows, ids)
    } else {
        rows.into_iter().map(|(cells, _, id)| (cells, vec![id])).unzip()
    };
    Ok(Table { columns, rows, ids, totals })
}

/// What field `name` of category `cat` sorts and groups by, where a row's value for it is `v`: a phase, its place
/// in the project's order (a phase never taken down comes after every phase), not its name; the rest, itself.
fn sorts_as(m: &Model, cat: &str, name: &str, v: Value) -> Value {
    if !matches!(name, phasing::CREATED | phasing::DEMOLISHED) || !own_field(cat, name) {
        return v;
    }
    serde_json::json!(v.as_str().and_then(|p| phasing::index(m, p)).unwrap_or(m.phases.len()))
}

/// The numbers among `values`, summed.
fn sum<'a>(values: impl Iterator<Item = &'a Value>) -> Value {
    serde_json::json!(fine(values.filter_map(Value::as_f64).sum::<f64>()))
}

/// Whether filter `f` keeps a value `v` of a field holding `kind`: text in any case; numbers as the
/// schedule shows them in `units` (two that show the same are equal); no value only for
/// `has-no-value` and the filters saying "not".
fn keeps(f: &Filter, v: &Value, kind: Option<Kind>, units: Units) -> bool {
    let empty = v.is_null() || v.as_str() == Some("");
    let text = |v: &Value| cell(v).to_lowercase();
    let (a, b) = (text(v), text(&f.value));
    let numbers = (v.as_f64(), f.value.as_f64(), kind.filter(|k| *k != Kind::Text));
    let order = || match numbers {
        (Some(x), Some(y), Some(k)) if shown(units, k, &serde_json::json!(x)) == shown(units, k, &serde_json::json!(y)) => Ordering::Equal,
        (Some(x), Some(y), Some(_)) => x.total_cmp(&y),
        _ => natural(&Value::String(a.clone()), &Value::String(b.clone())),
    };
    let same = || match numbers {
        (Some(_), Some(_), Some(_)) => order() == Ordering::Equal,
        _ => a == b,
    };
    match f.op {
        Op::HasValue => !empty,
        Op::HasNoValue => empty,
        Op::NotEquals => empty || !same(),
        Op::NotContains => empty || !a.contains(&b),
        Op::NotBeginsWith => empty || !a.starts_with(&b),
        Op::NotEndsWith => empty || !a.ends_with(&b),
        _ if empty => false,
        Op::Equals => same(),
        Op::Contains => a.contains(&b),
        Op::BeginsWith => a.starts_with(&b),
        Op::EndsWith => a.ends_with(&b),
        Op::Greater => order() == Ordering::Greater,
        Op::GreaterOrEqual => order() != Ordering::Less,
        Op::Less => order() == Ordering::Less,
        Op::LessOrEqual => order() != Ordering::Greater,
    }
}

/// A column's heading as a schedule shows it in `units`: an area's says m² or ft².
pub fn heading(units: Units, column: &Column) -> String {
    match column.kind {
        Kind::Area => format!(ui_msg!("{} ({})"), column.heading, units.area(0.0).1),
        Kind::Volume => format!(ui_msg!("{} ({})"), column.heading, units.volume(0.0).1),
        _ => column.heading.clone(),
    }
}

/// A column's heading as a schedule shows it when its cells carry their units: no unit in the heading, so no unit twice.
pub fn heading_shown(units: Units, display: &crate::units::DisplayUnits, show_units: bool, column: &Column) -> String {
    if show_units {
        column.heading.clone()
    } else {
        match column.kind {
            Kind::Area => format!(ui_msg!("{} ({})"), column.heading, display.area(units, 0.0).1),
            Kind::Volume => format!(ui_msg!("{} ({})"), column.heading, display.volume(units, 0.0).1),
            _ => column.heading.clone(),
        }
    }
}

/// A cell as a schedule shows it in `units`: lengths as drawings show them; areas to two places,
/// so the column lines up; volumes to three; other numbers to the hundredth; yes or no as `Yes`
/// or `No` (English, for the caller to say in its language); text as it is.
pub fn shown(units: Units, kind: Kind, v: &Value) -> String {
    shown_to(units, None, kind, v)
}

/// [`shown`] with lengths to a project's `decimals` (`Model::decimals`).
pub fn shown_to(units: Units, decimals: Option<u8>, kind: Kind, v: &Value) -> String {
    let display = crate::units::DisplayUnits::default();
    shown_style(Show { units, display: &display, decimals, show_units: false, signs: None, rounding: None }, kind, v)
}

/// The look a schedule's cells are shown in: the project's units and the user's settings.
#[derive(Clone)]
pub struct Show<'a> {
    pub units: Units,
    pub display: &'a crate::units::DisplayUnits,
    pub decimals: Option<u8>,
    pub show_units: bool,
    pub signs: Option<crate::dims::Signs>,
    pub rounding: Option<u8>,
}

/// [`shown_to`] as the user's setting and the project's signs have it: with the unit beside the number, and lengths signed.
pub fn shown_style(show: Show<'_>, kind: Kind, v: &Value) -> String {
    let Show { units, display, decimals, show_units, signs, rounding } = show;
    let signed = |x: f64| {
        let x = rounding.map_or(x, |digits| units.round_before(x, digits));
        match &signs {
            Some(signs) if show_units => crate::dims::signed(units, decimals, signs, x),
            _ => units.length_to(x, decimals),
        }
    };
    match (v, kind) {
        (Value::Bool(b), _) => (if *b { msg!("Yes") } else { msg!("No") }).into(),
        (v, Kind::Length) if v.is_number() => signed(v.as_f64().unwrap_or(0.0)),
        (v, Kind::Area) if v.is_number() => {
            let (area, unit) = display.area(units, v.as_f64().unwrap_or(0.0) * 1e6);
            with_unit(format!("{area:.2}"), unit, show_units)
        }
        (v, Kind::Volume) if v.is_number() => {
            let (volume, unit) = display.volume(units, v.as_f64().unwrap_or(0.0) * 1e9);
            with_unit(format!("{volume:.3}"), unit, show_units)
        }
        (Value::Number(x), _) => format!("{}", (x.as_f64().unwrap_or(0.0) * 100.0).round() / 100.0 + 0.0),
        (v, _) => cell(v),
    }
}

/// `number` with its unit, when the setting shows units in values.
fn with_unit(number: String, unit: &str, show_units: bool) -> String {
    if show_units { format!("{number} {unit}") } else { number }
}

/// Two texts in the order `natural` puts them.
pub fn natural_text(a: &str, b: &str) -> Ordering {
    natural(&Value::String(a.into()), &Value::String(b.into()))
}

/// Numbers (and numeric text such as marks "2" and "10") by value first, then other text, in any
/// case first.
fn natural(a: &Value, b: &Value) -> Ordering {
    let key = |v: &Value| {
        let s = cell(v);
        (s.trim().parse::<f64>().ok(), s.to_lowercase(), s)
    };
    match (key(a), key(b)) {
        ((Some(x), _, _), (Some(y), _, _)) => x.total_cmp(&y),
        ((Some(_), _, _), (None, _, _)) => Ordering::Less,
        ((None, _, _), (Some(_), _, _)) => Ordering::Greater,
        ((None, x, s), (None, y, t)) => x.cmp(&y).then(s.cmp(&t)),
    }
}

fn cell(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// The table as CSV: its headings (in metric), its rows, then its totals. Text a spreadsheet would
/// take for a formula (`=`, `+`, `-`, `@` first) starts with a `'`.
pub fn to_csv(t: &Table) -> String {
    let quote = |s: String| if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
    let text = |s: String| if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s };
    let mut out = t.columns.iter().map(|c| quote(text(heading(Units::Millimetres, c)))).collect::<Vec<_>>().join(",");
    out.push('\n');
    for row in t.rows.iter().chain(&t.totals) {
        let cells: Vec<String> = row.iter().map(|v| quote(if v.is_string() { text(cell(v)) } else { cell(v) })).collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

/// The table as a workbook of one sheet named `name`: its headings (in metric) in bold, its rows, then its totals. Numbers
/// go in as numbers, so the spreadsheet sums them; text as text, never a formula.
pub fn to_xlsx(t: &Table, name: &str) -> Vec<u8> {
    let (headings, rows) = cells(t);
    crate::xlsx::workbook(name, &headings, &rows)
}

/// The table as an OpenDocument spreadsheet (`.ods`) of one sheet named `name`, as [`to_xlsx`] writes it.
pub fn to_ods(t: &Table, name: &str) -> Vec<u8> {
    let (headings, rows) = cells(t);
    crate::ods::spreadsheet(name, &headings, &rows)
}

/// The table's headings, and its rows and totals as a spreadsheet's cells: numbers as numbers, in millimetres.
fn cells(t: &Table) -> (Vec<String>, Vec<Vec<crate::xlsx::Cell>>) {
    use crate::xlsx::Cell;
    let headings: Vec<String> = t.columns.iter().map(|c| heading(Units::Millimetres, c)).collect();
    let rows: Vec<Vec<Cell>> = t
        .rows
        .iter()
        .chain(&t.totals)
        .map(|row| {
            row.iter()
                .map(|v| match v {
                    Value::Number(x) => x.as_f64().map_or(Cell::Empty, Cell::Number),
                    Value::Null => Cell::Empty,
                    v => Cell::Text(cell(v)),
                })
                .collect()
        })
        .collect();
    (headings, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    fn house() -> Session {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               wall {"points": [[5000,0],[5000,6000]], "type": "Interior - 100mm"}
               room {"point": [6500, 3000], "name": "Kitchen"}
               room {"point": [2000, 3000], "name": "Living", "number": "10"}
               door {"at": [6000, 0], "mark": "D2"}
               door {"at": [2000, 0]}"#,
        )
        .unwrap();
        s
    }

    fn of(cat: &str) -> Schedule {
        Schedule { name: String::new(), of: cat.into(), ..Schedule::default() }
    }

    fn headings(t: &Table) -> Vec<String> {
        t.columns.iter().map(|c| heading(Units::Millimetres, c)).collect()
    }

    #[test]
    fn room_schedules_list_number_name_level_area_and_perimeter_in_number_order() {
        let t = table(&house().model, &of("rooms")).unwrap();
        assert_eq!(headings(&t), ["Number", "Name", "Level", "Area (m²)", "Perimeter"]);
        assert_eq!(
            t.rows,
            [
                vec![json!("1"), json!("Kitchen"), json!("Level 1"), json!(18.0), json!(18000.0)],
                vec![json!("10"), json!("Living"), json!("Level 1"), json!(30.0), json!(22000.0)],
            ]
        );
        assert!(t.totals.is_none());
    }

    #[test]
    fn a_schedules_table_is_kept_for_the_model_and_made_again_after_an_edit() {
        let mut s = house();
        let sc = of("rooms");
        let a = table_kept(&s.model, None, &sc).unwrap();
        let b = table_kept(&s.model, None, &sc).unwrap();
        assert!(Arc::ptr_eq(&a, &b), "a second look at one model finds the table it found");
        let t = table(&s.model, &sc).unwrap();
        assert_eq!(
            (&a.columns, &a.rows, &a.ids, &a.totals),
            (&t.columns, &t.rows, &t.ids, &t.totals),
            "the kept table is the one made again"
        );
        let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        s.execute("move", &json!({"ids": [wall], "by": [10.0, 0.0]})).unwrap();
        let c = table_kept(&s.model, None, &sc).unwrap();
        assert!(!Arc::ptr_eq(&a, &c), "an edit's model finds the table again");
        let oracle = table(&s.model, &sc).unwrap();
        assert_eq!(
            (&c.columns, &c.rows, &c.ids, &c.totals),
            (&oracle.columns, &oracle.rows, &oracle.ids, &oracle.totals),
            "the table made again is the oracle's"
        );
    }

    #[test]
    fn a_kept_table_is_made_again_when_the_same_models_elements_change() {
        let s = house();
        let sc = of("rooms");
        let mut m = (*s.model).clone();
        let a = table_kept(&m, None, &sc).unwrap();
        let wall = m.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        if let Some(Element::Wall(w)) = m.elements.get_mut(wall) {
            w.height += 10.0;
        }
        let b = table_kept(&m, None, &sc).unwrap();
        assert!(!Arc::ptr_eq(&a, &b), "the same model's changed elements find the table again");
        let oracle = table(&m, &sc).unwrap();
        assert_eq!(
            (&b.columns, &b.rows, &b.ids, &b.totals),
            (&oracle.columns, &oracle.rows, &oracle.ids, &oracle.totals),
            "the table made again is the oracle's"
        );
    }

    #[test]
    fn an_edit_lets_go_of_the_table_its_undo_step_kept() {
        let mut s = house();
        let sc = of("rooms");
        let a = table_kept(&s.model, None, &sc).unwrap();
        let weak = Arc::downgrade(&a);
        drop(a);
        let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        s.execute("move", &json!({"ids": [wall], "by": [10.0, 0.0]})).unwrap();
        assert!(weak.upgrade().is_none(), "the model in the undo history lets go of its table");
        let b = table_kept(&s.model, None, &sc).unwrap();
        let weak = Arc::downgrade(&b);
        drop(b);
        s.execute("undo", &json!({})).unwrap();
        assert!(weak.upgrade().is_none(), "the model a step back leaves lets go of its table");
    }

    #[test]
    fn a_built_in_schedule_and_the_projects_own_are_kept_apart() {
        let mut s = house();
        s.execute("schedule", &json!({"name": "Rooms", "category": "rooms"})).unwrap();
        let (id, sc) =
            s.model.elements.iter().find_map(|(id, e)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None }).unwrap();
        let a = table_kept(&s.model, None, &of("rooms")).unwrap();
        let b = table_kept(&s.model, Some(id), &sc).unwrap();
        assert!(!Arc::ptr_eq(&a, &b), "the built-in and the project's own are kept apart");
        let again = table_kept(&s.model, Some(id), &sc).unwrap();
        assert!(Arc::ptr_eq(&b, &again), "and each answer is kept");
    }

    #[test]
    fn door_schedules_read_sizes_from_the_type() {
        let t = table(&house().model, &of("Door")).unwrap();
        assert_eq!(headings(&t), ["Mark", "Type", "Width", "Height", "Level", "Wall"]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0][0], "1", "numbers before other marks");
        assert_eq!((&t.rows[1][0], &t.rows[1][2], &t.rows[1][3]), (&json!("D2"), &json!(900.0), &json!(2100.0)));
    }

    #[test]
    fn unknown_categories_name_the_schedules_there_are() {
        let e = table(&house().model, &of("clouds")).err().unwrap();
        assert!(e.contains("room") && e.contains("stair"), "{e}");
    }

    #[test]
    fn schedules_show_lengths_and_areas_in_the_project_units() {
        let (ft, m) = (Units::FeetInches, Units::Metres);
        let area = Column { heading: "Area".into(), kind: Kind::Area };
        assert_eq!((heading(ft, &area), shown(ft, Kind::Area, &json!(18.0))), ("Area (ft²)".into(), "193.75".into()));
        assert_eq!((heading(m, &area), shown(m, Kind::Area, &json!(18.0))), ("Area (m²)".into(), "18.00".into()));
        assert_eq!([shown(m, Kind::Length, &json!(900.0)), shown(ft, Kind::Length, &json!(900.0))], ["0.90", "2'-11 7/16\""]);
        assert_eq!([shown(ft, Kind::Text, &json!("D2")), shown(ft, Kind::Number, &json!(4))], ["D2", "4"]);
        assert_eq!([shown(m, Kind::YesNo, &json!(true)), shown(m, Kind::Number, &json!(2.0 / 3.0))], ["Yes", "0.67"]);
    }

    #[test]
    fn filters_compare_values_as_the_schedule_shows_them() {
        let (ft, feet) = (Units::FeetInches, Units::Feet);
        let filter = |op, value| Filter { field: String::new(), op, value };
        // 2'-11 7/16" typed is 900.1125 mm: a 900 mm door shows the same.
        assert!(keeps(&filter(Op::Equals, json!(900.1125)), &json!(900.0), Some(Kind::Length), ft));
        assert!(!keeps(&filter(Op::Equals, json!(910.0)), &json!(900.0), Some(Kind::Length), ft));
        // 18 m² shows 193.75 ft²; 193.75 typed is a hair under it.
        assert!(keeps(&filter(Op::LessOrEqual, json!(193.75 * 0.09290304)), &json!(18.0), Some(Kind::Area), feet));
        assert!(!keeps(&filter(Op::Less, json!(193.75 * 0.09290304)), &json!(18.0), Some(Kind::Area), feet));
    }

    #[test]
    fn csv_leaves_no_text_a_spreadsheet_would_take_for_a_formula() {
        let t = Table {
            columns: vec![Column { heading: "Name".into(), kind: Kind::Text }, Column { heading: "Offset".into(), kind: Kind::Length }],
            rows: vec![vec![json!("=1+1"), json!(-5.0)], vec![json!("@SUM(A1)"), json!(5.0)]],
            ids: Vec::new(),
            totals: None,
        };
        assert_eq!(to_csv(&t), "Name,Offset\n'=1+1,-5.0\n'@SUM(A1),5.0\n");
    }

    #[test]
    fn a_schedule_goes_to_a_workbook_with_its_numbers_as_numbers() {
        let t = table(&house().model, &of("rooms")).unwrap();
        let parts = crate::xlsx::unzip(&to_xlsx(&t, "Room Schedule"));
        assert!(parts["xl/workbook.xml"].contains(r#"name="Room Schedule""#));
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        assert!(sheet.contains(r#"<t xml:space="preserve">Area (m²)</t>"#), "{sheet}");
        assert!(sheet.contains(r#"<t xml:space="preserve">Kitchen</t></is></c><c r="C2" t="inlineStr"><is><t xml:space="preserve">Level 1</t></is></c><c r="D2"><v>18</v></c><c r="E2"><v>18000</v></c>"#), "{sheet}");
    }

    fn multi(cats: &[&str], fields: &[&str]) -> Schedule {
        Schedule {
            of: MULTI.into(),
            categories: cats.iter().map(|c| c.to_string()).collect(),
            fields: fields.iter().map(|f| Field { name: f.to_string(), ..Field::default() }).collect(),
            ..Schedule::default()
        }
    }

    #[test]
    fn a_multi_category_schedule_lists_its_categories_elements_with_the_fields_they_share() {
        let m = house().model;
        let sc = multi(&["walls", "door"], &["Category", "Type", "Width", "Height", "Length", "Area", "Count"]);
        check(&m, &sc).unwrap();
        let t = table(&m, &sc).unwrap();
        assert_eq!(headings(&t), ["Category", "Type", "Width", "Height", "Length", "Area (m²)", "Count"]);
        assert_eq!(t.rows.len(), 7, "five walls and two doors, no rooms");
        let doors: Vec<&Vec<Value>> = t.rows.iter().filter(|r| r[0] == "door").collect();
        assert_eq!(doors.len(), 2, "sorted by its first column, the doors first");
        assert_eq!((&doors[0][2], &doors[0][3], &doors[0][4]), (&json!(900.0), &json!(2100.0), &Value::Null), "a door has no length");
        assert_eq!(doors[0][5], json!(1.89), "a door's area is its width by its height");
        for wall in t.rows.iter().filter(|r| r[0] == "wall") {
            assert_eq!(wall[2], Value::Null, "a wall has a thickness, not a width");
            let (l, h) = (wall[4].as_f64().unwrap(), wall[3].as_f64().unwrap());
            assert!(l > 0.0 && h > 0.0, "{wall:?}");
            let area = wall[5].as_f64().unwrap();
            assert!(area > 0.0 && area <= fine(l * h / 1e6), "a wall's area is its length by its height, less its openings");
        }
    }

    #[test]
    fn a_multi_category_schedule_filters_groups_and_totals_as_any_other() {
        let m = house().model;
        let mut sc = multi(&[], &["Category", "Type", "Count"]);
        sc.sort = vec![Sort { field: "Category".into(), descending: false }];
        sc.grouped = true;
        let t = table(&m, &sc).unwrap();
        assert_eq!(
            t.rows,
            [vec![json!("door"), json!("Single 900 x 2100"), json!(2.0)], vec![json!("wall"), Value::Null, json!(5.0)]],
            "rooms aren't built"
        );
        assert_eq!(t.ids.iter().map(Vec::len).collect::<Vec<_>>(), [2, 5]);
        sc.grouped = false;
        sc.filters = vec![Filter { field: "Category".into(), op: Op::Equals, value: json!("Door") }];
        assert_eq!(table(&m, &sc).unwrap().rows.len(), 2);
    }

    #[test]
    fn a_multi_category_schedule_reads_its_materials_from_its_types() {
        let mut s = house();
        s.script(
            r#"type {"category": "wall", "name": "Cavity", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Concrete block", "thickness": 140}]}
               type {"category": "wall", "name": "Lined", "layers": [{"function": "finish", "material": "Plaster", "thickness": 10}, {"function": "finish", "material": "Brick", "thickness": 100}]}
               wall {"points": [[0,-2000],[4000,-2000]], "type": "Cavity"}
               wall {"points": [[0,-4000],[4000,-4000]], "type": "Lined"}"#,
        )
        .unwrap();
        let mut sc = multi(&["wall"], &["Type", "Material"]);
        sc.grouped = true;
        sc.sort = vec![Sort { field: "Type".into(), descending: false }];
        let t = table(&s.model, &sc).unwrap();
        let material = |ty: &str| t.rows.iter().find(|r| r[0] == ty).map(|r| r[1].clone());
        assert_eq!(material("Cavity"), Some(json!("Concrete block")), "its structure layer's");
        assert_eq!(material("Lined"), Some(json!("Brick")), "with none, its thickest layer's");
        assert_eq!(material("Interior - 100mm"), Some(Value::Null), "a type of no layers says none");
    }

    #[test]
    fn only_a_multi_category_schedule_lists_categories_and_only_their_shared_fields() {
        let m = house().model;
        let e = check(&m, &Schedule { categories: vec!["door".into()], ..of("wall") }).unwrap_err();
        assert!(e.contains("multi-category"), "{e}");
        let e = check(&m, &multi(&["door", "clouds"], &[])).unwrap_err();
        assert!(e.contains("cloud") && e.contains("stair"), "{e}");
        let e = check(&m, &multi(&["door"], &["Sill"])).unwrap_err();
        assert!(e.contains("Sill") && e.contains("Category"), "{e}");
        assert_eq!(defaults(MULTI).len(), 11);
    }

    #[test]
    fn csv_quotes_the_cells_that_need_it_and_ends_with_the_totals() {
        let column = |h: &str, kind| Column { heading: h.into(), kind };
        let t = Table {
            columns: vec![column("Name", Kind::Text), column("Area", Kind::Area)],
            rows: vec![vec![json!("A, B"), json!(1.5)], vec![json!("say \"hi\""), Value::Null]],
            ids: Vec::new(),
            totals: Some(vec![Value::Null, json!(1.5)]),
        };
        assert_eq!(to_csv(&t), "Name,Area (m²)\n\"A, B\",1.5\n\"say \"\"hi\"\"\",\n,1.5\n");
    }
}
