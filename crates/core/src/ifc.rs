//! IFC4 export (ISO 16739 as an ISO 10303-21 STEP file), the open BIM exchange format every BIM
//! tool reads. Levels become building storeys; walls (their plan outline, mitred where they join,
//! curved or straight), slabs, ceilings (coverings), spaces and columns get swept-solid bodies,
//! roofs, sloped slabs and walls attached to them closed shells of flat faces; each door and window
//! fills an opening element that voids its wall, so readers cut the hole, and a shaft voids each
//! slab, ceiling and roof it passes through with one; compound walls carry their layers as a
//! material layer set. A stair or a ramp is the sum of its parts: its flights, its landings and
//! the railings along it; a railing carries its rail's top line as its axis. What an element holds
//! of the project's parameters, and of its phase and design option, goes in property sets of its own;
//! the project's phases and design option sets in one on the project.

use bimcraft_i18n::ui_msg;
use std::borrow::Cow;

pub mod classes;
mod coverings;
mod family_metadata;
mod hvac;
pub(crate) mod members;
pub(crate) use family_metadata::FAMILY_PARAMETERS;
mod v2x3;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use crate::family::{ConnectorKind, Piece};
use crate::geom::{self, P2};
use serde_json::Value;

use crate::model::{Element, Function, Guid, Id, Layer, Model, Operation, ParameterKind, Railing, RoomArea, heading, mix};
use crate::phasing;
use crate::quantities;
use crate::stairs;
use crate::view3d::P3;
use crate::walls::{self, Axis};

// What a GlobalId is for, so each one stays the same from export to export.
const PROJECT: u64 = 1;
const SITE: u64 = 2;
const BUILDING: u64 = 3;
const STOREY: u64 = 4;
const ELEMENT: u64 = 5;
const OPENING: u64 = 6;
const VOIDS: u64 = 7;
const FILLS: u64 = 8;
const AGGREGATES: u64 = 9;
const CONTAINS: u64 = 10;
const SPACES: u64 = 11;
const MATERIALS: u64 = 12;
const SHAFT: u64 = 13;
const SHAFT_VOIDS: u64 = 14;
const FLIGHT: u64 = 15;
const LANDING: u64 = 16;
const PARTS: u64 = 17;
const SLAB_MATERIALS: u64 = 18;
const COMPONENT_MATERIALS: u64 = 19;
const PROPERTIES: u64 = 20;
const DEFINES: u64 = 21;
const PHASED: u64 = 22;
const PHASED_DEFINES: u64 = 23;
const RUN_MATERIALS: u64 = 40;
const RUN_PROPERTIES: u64 = 41;
const RUN_DEFINES: u64 = 42;
const COMMON: u64 = 43;
const COMMON_DEFINES: u64 = 44;
const SYSTEMS: u64 = 45;
const SYSTEM_MEMBERS: u64 = 46;
const LOFTED: u64 = 47;
const LOFTED_DEFINES: u64 = 48;
const QUANTITIES: u64 = 49;
const QUANTITY_DEFINES: u64 = 50;
const TYPES: u64 = 51;
const TYPE_DEFINES: u64 = 52;
const DEVICE: u64 = 53;
const DEVICE_DEFINES: u64 = 54;
const CONNECTOR: u64 = 55;
const CONNECTOR_DEFINES: u64 = 56;
/// A sub-division's curbs, a product of their own.
const KERB: u64 = 111;
/// A room region of a floor, a ceiling or a wall, its aggregation to the element, and its material.
const REGION_PART: u64 = 125;
const REGION_PARTS: u64 = 126;
const REGION_MATERIALS: u64 = 127;
const TYPE_MATERIALS: u64 = 57;
const USAGE_MATERIALS: u64 = 58;
const CLASSIFIES: u64 = 59;
const REFERENCED: u64 = 60;
const WALLED: u64 = 61;
const WALLED_DEFINES: u64 = 62;
const FACE_OPENING: u64 = 63;
const FACE_VOIDS: u64 = 64;
const CIRCUIT_PARTS: u64 = 65;
const CIRCUIT_PROPERTIES: u64 = 66;
const CIRCUIT_DEFINES: u64 = 67;
const BREAKER: u64 = 68;
const BREAKER_PROPERTIES: u64 = 69;
const BREAKER_DEFINES: u64 = 70;
const DISTRIBUTION: u64 = 71;
const DISTRIBUTION_MEMBERS: u64 = 72;
const GRID: u64 = 73;
const GRID_CONTAINS: u64 = 74;
const PLOT_PROPERTIES: u64 = 75;
const PLOT_DEFINES: u64 = 76;
const PLOT_NAMES: u64 = 77;
const PLOT_NAMES_DEFINES: u64 = 78;
const PANEL_PROPERTIES: u64 = 79;
const PANEL_DEFINES: u64 = 80;
const PLANT_PROPERTIES: u64 = 112;
const PLANT_DEFINES: u64 = 113;
/// A planting area's own set, and its plants' material and parameters, said once for each plant of its mix.
const AREA_PROPERTIES: u64 = 120;
const AREA_DEFINES: u64 = 121;
const PLANTS_MATERIALS: u64 = 122;
const PLANTS_PROPERTIES: u64 = 123;
const PLANTS_DEFINES: u64 = 124;
/// What a placed family says of its capacity, its airflow and how it hangs (`ifc/hvac.rs`).
const HVAC_PSET: u64 = 138;
const HVAC_DEFINES: u64 = 139;
const DISTRIBUTION_SERVES: u64 = 81;
const CIRCUIT_MEMBERS: u64 = 82;
const CLASSIFIED: u64 = 83;
const INFO: u64 = 84;
const INFO_DEFINES: u64 = 85;
const MAP: u64 = 86;
const MAP_DEFINES: u64 = 87;
const CRS: u64 = 88;
const CRS_DEFINES: u64 = 89;
const STAIR_COVERS: u64 = 90;
const STAIR_MEMBERS: u64 = 91;
const FLIGHT_PSET: u64 = 94;
const FLIGHT_PSET_DEFINES: u64 = 95;
const STAIR_OWN: u64 = 96;
const STAIR_OWN_DEFINES: u64 = 97;
const STAIR_MATERIALS: u64 = 98;
const CURTAIN_PART: u64 = 99;
const CURTAIN_MATERIALS: u64 = 100;
/// The project's classification tables' codes (`classify`).
const CODES_CLASSIFIED: u64 = 101;
/// A framed wall's, floor's or roof's members, and their material.
const FRAMING_MEMBER: u64 = 102;
const FRAMING_MATERIALS: u64 = 103;
/// A truss's pieces, and what they are made of.
const TRUSS_PIECE: u64 = 140;
const TRUSS_MATERIALS: u64 = 141;
/// Each truss of a run past the first, which is the element's own, and its pieces in it.
const TRUSS_PLACE: u64 = 142;
const TRUSS_PARTS: u64 = 143;
/// A railing's parts, each a product of its own; the railing made of them; and each one's material.
const RAILING_PART: u64 = 104;
const RAILING_PARTS: u64 = 105;
const RAILING_PART_MATERIALS: u64 = 106;
const JOINS: u64 = 107;
/// A shared nested occurrence's parameters and relation, and its type's default parameters.
const NESTED_PSET: u64 = 108;
const NESTED_DEFINES: u64 = 109;
const NESTED_TYPE_PSET: u64 = 110;
/// A wall sweep's or a fascia's covering of its host, its material, and its property sets.
const COVERS: u64 = 117;
const COVERING_MATERIALS: u64 = 118;
const COVERING_COMMON: u64 = 119;
const COVERING_COMMON_DEFINES: u64 = 114;
const COVERING_OWN: u64 = 115;
const COVERING_OWN_DEFINES: u64 = 116;
/// A wall reveal's voiding of its wall.
const REVEAL_VOIDS: u64 = 125;
/// A stair's nosing and its cove where they are of a material of their own, each a covering, and that material.
const STAIR_TRIM: u64 = 130;
const STAIR_TRIM_MATERIALS: u64 = 131;
/// A routed run's end or a component's connector (`routing::exchange`), the ports nested in each product, and each pair
/// of them joined.
const PORT: u64 = 132;
const PORT_NESTS: u64 = 133;
const PORT_JOINS: u64 = 134;
/// The reinforcing bars of one steel, each steel's a relation of its own.
const REBAR_MATERIALS: u64 = 144;

/// Site footprint metadata in curve order: Names, Guids and Levels (native GUIDs).
pub const PROPERTY_LINES: &str = "BIMCraft_PropertyLines";
/// The object type terrain is written with: a toposolid's and a toposurface's `IfcGeographicElement`, and the proxy
/// IFC2x3 has in its place, which is known as terrain by it alone.
pub const TERRAIN: &str = "TERRAIN";
/// The quantity set of a terrain's element: IFC names none for a geographic element.
pub const TERRAIN_QUANTITIES: &str = "BaseQuantities";

/// The property set an element's values of the project's parameters go in, less those whose parameter names another set for
/// its category.
pub const PARAMETERS: &str = "Project Parameters";

/// The set an element's `Pset_ElectricalDeviceCommon`'s values go in, of a device's power connector.
const DEVICE_SET: &str = "Pset_ElectricalDeviceCommon";

/// Whether a project parameter's values may go in IFC in property set `name`: not one BIMCraft reads into fields of its own, nor
/// its project parameters' own set, which is where a parameter naming no set goes.
pub fn foreign_set(name: &str) -> bool {
    name != PARAMETERS && name != SEPARATION && !name.starts_with("BIMCraft_")
}

/// Whether the export writes property `name` of set `set` itself, from what an element is: its `LoadBearing` and `Status` in
/// its `Pset_*Common`, a device's poles, power factor and voltage. Walls have no built-in structural flag.
pub fn own_property(set: &str, name: &str) -> bool {
    let common = set.starts_with("Pset_") && set.ends_with("Common");
    (common && (name == "Status" || (name == "LoadBearing" && set != "Pset_WallCommon")))
        || (set == DEVICE_SET && matches!(name, "NumberOfPoles" | "PowerFactor" | "RatedVoltage"))
        || stair_property(set, name)
}

/// Whether property `name` of set `set` is one the export works out of a stair itself, in its common set and its flights':
/// what the stair is (its risers, its going, its headroom), never a parameter of it, so an import leaves it out.
pub fn stair_property(set: &str, name: &str) -> bool {
    matches!(set, "Pset_StairCommon" | "Pset_StairFlightCommon")
        && matches!(
            name,
            "NumberOfRiser"
                | "NumberOfTreads"
                | "RiserHeight"
                | "TreadLength"
                | "NosingLength"
                | "WalkingLineOffset"
                | "RequiredHeadroom"
                | "Headroom"
                | "WaistThickness"
                | "IsExternal"
        )
}

/// A number for `text`, the same each time: what keys a GlobalId made for a name.
fn key_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The property set a run's justification and category go in (its system is an IfcSystem it is assigned to).
pub const RUN: &str = "BIMCraft_Run";
/// BIMCraft's own property set on a stair: the stair as BIMCraft holds it (its path, spiral, sketch, winders, landings),
/// and its type, so an import makes it a stair again rather than measuring its solids.
pub const STAIR: &str = "BIMCraft_Stair";

/// The property set a distribution board's data goes in: `Mains` (amperes), `Slots`, `DistributionSystem` (its name) and `SupplyFrom`
/// (the GlobalId of the board that supplies it). The system is also an IfcDistributionSystem the board is assigned to, which is
/// what another tool reads it from.
pub const PANEL: &str = "BIMCraft_Panel";
/// The property set a planting component's plant parameters go in: its botanical and common name, its habit, its sizes
/// and what it asks for, as the plant database has them ([`crate::plants::params`]).
pub const PLANTING: &str = "BIMCraft_Planting";
/// A planting area's own: how many plants it has, how close they stand and its area.
pub const PLANTING_AREA: &str = "BIMCraft_PlantingArea";
/// A hedge's own: how many plants it has, in how many rows, how far apart, and how long it is.
pub const HEDGE: &str = "BIMCraft_Hedge";
/// A creeper's own: how many leaves it is drawn with, how thick they grow and the area it covers.
pub const CREEPER: &str = "BIMCraft_Creeper";

/// The property set a circuit's own data goes in, on its `IfcDistributionCircuit`: `Number`, `Rating` (the breaker, amperes), `Poles`,
/// `Voltage` (the name, when it names one), `Classification`, `DemandFactor`, `Panel` (the GlobalId of its board, which is the
/// board's GUID) and `Wires` (JSON). Its devices are what is assigned to it, with its breaker, an `IfcProtectiveDevice`.
pub const CIRCUIT_SET: &str = "BIMCraft_Circuit";

/// The property set a lofted mass records its ordered footprint and top outlines in: `Loft`, JSON `{bottom, top}`.
/// The closed face set may add vertices along these outlines to join the two.
pub const LOFT: &str = "BIMCraft_Mass";

/// A wall's authored location line (`Location`), and the GlobalIds of the roof or floor its top and base follow
/// (`AttachTop`, `AttachBase`). Its Axis representation lies on that location line. `Base` and `Top` are its own base and top
/// over its placement, where its joins leave it no body that low or that high.
pub const WALL: &str = "BIMCraft_Wall";

/// The object type a room separation line's virtual element carries, which the import reads it back by.
pub const SEPARATION: &str = "RoomSeparation";

/// A lone grid axis cannot form an IfcGrid's two nonempty, disjoint axis sets. Its curve annotation carries this object
/// type so import can restore it as a native grid rather than inventing another axis.
pub const GRID_AXIS: &str = "BIMCraft_GridAxis";

/// The property set what a placed device's connector says that IFC's `Pset_ElectricalDeviceCommon` has no property for goes
/// in: its load in VA (in all, and `LoadVAPhase1`… for each phase), its system and its classification.
pub const CONNECTOR_SET: &str = "BIMCraft_Connector";

/// The property set on the project its information goes in, each field under the name Revit gives it
/// (`project_info::FIELDS`): what IFC's own attributes (the project's phase, the building's name and address) don't hold, and
/// those too, as typed, so they come back as they were.
pub const PROJECT_INFO: &str = "BIMCraft_ProjectInformation";

/// The property set an element's phase and design option go in; on the project, its phases and design option sets.
pub const PHASING: &str = "BIMCraft_Phasing";

/// The GlobalIds an IFC file gave its project, its site and its building, so a model read from one writes them back as they
/// were; what a project of BIMCraft's own never has, and the export makes from the model's `uid`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpatialGuids {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub building: Option<Guid>,
}

impl SpatialGuids {
    pub fn is_empty(&self) -> bool {
        *self == SpatialGuids::default()
    }
}

/// What a `Phase Created` says of itself when the element holds none: it was made in the first phase.
pub const IMPLIED: &str = "Implied: no phase is set for it, so it was made in the first phase";

/// What a stair's or a ramp's IFC type is, by its landings: `kind` is STAIR or RAMP.
/// A stair's predefined type, as IFC4 names the shapes: from its landings, its path's turns, or its spiral.
fn stair_shape(st: &crate::model::Stair) -> String {
    if st.spiral.is_some() {
        return ".SPIRAL_STAIR.".into();
    }
    if !st.path.is_empty() {
        if st.path.iter().any(|p| p.arc != 0.0) {
            return ".CURVED_RUN_STAIR.".into();
        }
        // The turns between its flights: those at both ends of a landing are one turn.
        let mut turns: Vec<f64> = Vec::new();
        let mut from = st.start;
        let mut way: Option<f64> = None;
        let mut pending = 0.0;
        for p in &st.path {
            let d = p.to - from;
            if d.length() < 1e-6 {
                continue;
            }
            let a = d.1.atan2(d.0).to_degrees();
            if let Some(w) = way {
                pending += (a - w + 540.0).rem_euclid(360.0) - 180.0;
            }
            if !p.landing {
                if pending.abs() > 1.0 {
                    turns.push(pending);
                }
                pending = 0.0;
            }
            way = Some(a);
            from = p.to;
        }
        if st.path.iter().any(|p| p.winders > 0) {
            return match turns.len() {
                1 => ".QUARTER_WINDING_STAIR.".into(),
                2 if turns.windows(2).all(|p| p.first().map(|t| t.signum()) == p.get(1).map(|t| t.signum())) => {
                    ".HALF_WINDING_STAIR.".into()
                }
                _ => ".NOTDEFINED.".into(),
            };
        }
        let turned: Vec<crate::model::Landing> =
            turns.iter().map(|t| crate::model::Landing { turn: (t / 90.0).round() * 90.0, ..Default::default() }).collect();
        let landings = st.path.iter().filter(|p| p.landing).count();
        if turned.is_empty() && landings > 0 {
            return ".TWO_STRAIGHT_RUN_STAIR.".into();
        }
        return shape_of(&turned, "STAIR");
    }
    if st.landings.iter().any(|l| l.winders > 0) {
        return match st.landings.len() {
            1 => ".QUARTER_WINDING_STAIR.".into(),
            2 => ".HALF_WINDING_STAIR.".into(),
            _ => ".NOTDEFINED.".into(),
        };
    }
    shape_of(&st.landings, "STAIR")
}

fn shape_of(landings: &[crate::model::Landing], kind: &str) -> String {
    let turns: Vec<f64> = landings.iter().map(|l| l.turn).collect();
    let shape = match turns.as_slice() {
        [] => "STRAIGHT_RUN",
        [0.0] => "TWO_STRAIGHT_RUN",
        [t] if t.abs() == 90.0 => "QUARTER_TURN",
        [t] if t.abs() == 180.0 => "HALF_TURN",
        [a, b] if a.abs() == 90.0 && a == b => "TWO_QUARTER_TURN",
        _ => return ".NOTDEFINED.".into(),
    };
    format!(".{shape}_{kind}.")
}

/// The codes elements and their types hold from the project's classification tables, as ISO 16739's classification resource
/// has them: an `IfcClassification` for each system (its publisher, edition and name), an `IfcClassificationReference` for
/// each code held (its code, title and system), and an `IfcRelAssociatesClassification` from each code to the elements
/// that hold it, theirs or their type's. What it wrote, each product's parameters (the code's and its title's), which the
/// export then writes neither as properties nor as references of the parameter's own classification.
fn classify<'m>(w: &mut Step, m: &'m Model, products: &BTreeMap<Id, u64>) -> BTreeSet<(&'m str, u64)> {
    use crate::classification::{self as cls, Target};
    let mut codes: BTreeMap<(String, String), (u64, Vec<u64>)> = BTreeMap::new();
    let mut written = BTreeSet::new();
    for b in &m.classification.bindings {
        let (Some(table), Some(q)) = (m.classification.tables.get(&b.table), m.parameters.get(&b.parameter)) else { continue };
        let def = cls::system(&table.system);
        // One classification a system: Uniclass's Ss and Pr are both Uniclass 2015.
        let name = def.map_or_else(|| b.table.clone(), |d| d.name.to_string());
        for (&id, &ent) in products {
            let Some(e) = m.elements.get(id) else { continue };
            if !q.categories.iter().any(|c| c == e.category()) {
                continue;
            }
            let Some(item) = cls::current(m, b, &Target::Element(id)).and_then(|c| table.find(c)) else { continue };
            // One for each system, shared with a family's OmniClass and a parameter's own classification; one edition for
            // it, or none when its tables disagree: NBR 15965's parts came out years apart.
            let mut editions = m
                .classification
                .tables
                .values()
                .filter(|t| if def.is_some() { t.system == table.system } else { std::ptr::eq(*t, table) })
                .map(|t| t.edition.as_str());
            let first = editions.next().unwrap_or_default();
            let edition = (!first.is_empty() && editions.all(|e| e == first)).then_some(first);
            let system = w.classification_by(&name, def.map(|d| d.publisher).filter(|p| !p.is_empty()), edition);
            let entry = codes.entry((name.clone(), item.code.clone())).or_insert_with(|| {
                let r = w.add(format!("IFCCLASSIFICATIONREFERENCE($,{},{},#{system},$,$)", s(&item.code), s(&item.title)));
                (r, Vec::new())
            });
            if !entry.1.contains(&ent) {
                entry.1.push(ent);
            }
            written.insert((b.parameter.as_str(), ent));
            if let Some(title) = &b.title {
                written.insert((title.as_str(), ent));
            }
        }
    }
    for ((name, code), (r, ents)) in codes {
        let key = name
            .bytes()
            .chain([0])
            .chain(code.bytes())
            .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        w.add(format!("IFCRELASSOCIATESCLASSIFICATION({},$,$,$,({}),#{r})", w.guid(CODES_CLASSIFIED, key), refs(&ents)));
    }
    written
}

/// A STEP string literal: `'` doubled, `\` doubled, anything outside printable ASCII as `\X2\…\X0\`
/// (UCS-2), or past it as `\X4\…\X0\` (UCS-4).
fn s(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str(r"\\"),
            ' '..='~' => out.push(c),
            _ if u32::from(c) > 0xFFFF => {
                let _ = write!(out, r"\X4\{:08X}\X0\", u32::from(c));
            }
            _ => {
                let _ = write!(out, r"\X2\{:04X}\X0\", u32::from(c));
            }
        }
    }
    out.push('\'');
    out
}

/// A STEP real: always with a decimal point.
fn real(x: f64) -> String {
    let x = if x.is_finite() && x != 0.0 { x } else { 0.0 };
    format!("{x:.6}").trim_end_matches('0').to_string()
}

/// A direction's ratio: as a real, to twelve places, so a turn reads back to the millionth of a degree.
pub(crate) fn ratio(x: f64) -> String {
    let x = if x.is_finite() && x != 0.0 { x } else { 0.0 };
    format!("{x:.12}").trim_end_matches('0').to_string()
}

/// The digits of an IFC GlobalId, in order.
const DIGITS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

/// A profiled mullion's body: each region of its outline swept its length, up a vertical one and along a horizontal one, in
/// the part's axes (x along the wall, y across it, z up) from its box's centre.
fn profiled_mullion(w: &mut Step, pr: &crate::curtain::Profiled, size: [f64; 3], style: Option<u64>) -> u64 {
    let mut items = Vec::new();
    for r in pr.rings.iter() {
        let solid = if pr.upright {
            let profile = w.profile(&r.outer, &r.holes);
            let at = w.add(format!("IFCCARTESIANPOINT((0.,0.,{}))", real(-size[1] / 2.0)));
            let at = w.add(format!("IFCAXIS2PLACEMENT3D(#{at},$,$)"));
            w.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{at},#{},{})", w.z, real(size[1])))
        } else {
            // Swept along x: the profile's x up (the placement's x is z), its y across, which with the sweep along x is the
            // placement's -y, so the outline is mirrored to it and walked back.
            let flip = |ring: &[P2]| -> Vec<P2> { ring.iter().rev().map(|q| P2(q.0, -q.1)).collect() };
            let holes: Vec<Vec<P2>> = r.holes.iter().map(|h| flip(h)).collect();
            let profile = w.profile(&flip(&r.outer), &holes);
            let o = w.add(format!("IFCCARTESIANPOINT(({},0.,0.))", real(-size[0] / 2.0)));
            let z = w.add("IFCDIRECTION((1.,0.,0.))");
            let x = w.add("IFCDIRECTION((0.,0.,1.))");
            let at = w.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{z},#{x})"));
            w.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{at},#{},{})", w.z, real(size[0])))
        };
        if let Some(style) = style {
            w.add(format!("IFCSTYLEDITEM(#{solid},(#{style}),$)"));
        }
        items.push(solid);
    }
    let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','SweptSolid',({}))", w.body, refs(&items)));
    w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
}

/// A curtain wall: no body of its own, the sum of its mullions (`IfcMember`) and panels (`IfcPlate`), placed from it. Parts of
/// the same shape share one `IfcProductDefinitionShape`, so identical parts are written once. A part's GlobalId is made from
/// the wall's GUID and its address on the pattern, so it stays through every export while the wall does. Returns the wall.
fn curtain_wall(w: &mut Step, m: &Model, id: Id, wl: &crate::model::Wall, storey: u64) -> u64 {
    use crate::curtain::{self, PartKind};
    let u = Axis::of(wl).tangent(0.0);
    let at = w.place(Some(storey), (wl.start.0, wl.start.1, wl.base_offset), Some(u));
    let ent =
        w.add(format!("IFCCURTAINWALL({},$,{},$,{},#{at},$,'{id}',.NOTDEFINED.)", w.guid(ELEMENT, id), s(&wl.type_name), s(&wl.type_name)));
    w.typed("IFCCURTAINWALLTYPE", ".NOTDEFINED.", &wl.type_name, ent);
    let l = curtain::layout(m, wl);
    let plane = curtain::grid_plane(m, wl);
    let mut shapes: Vec<Option<u64>> = vec![None; l.shapes.len()];
    let mut parts = Vec::with_capacity(l.parts.len());
    let mut by_material: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let guid_of_wall = w.own.get(&id).map_or(u128::from(id), |g| g.as_u128());
    // A place a shaped wall's region cuts in two has a part for each piece, each its own GlobalId.
    let mut seen: HashMap<crate::curtain::Address, u32> = HashMap::new();
    for p in &l.parts {
        let Some(shape) = l.shapes.get(p.shape as usize) else { continue };
        let material = shape.material_in(m).unwrap_or_default().to_string();
        let body = match shapes.get(p.shape as usize).copied().flatten() {
            Some(body) => body,
            None => {
                let [da, dz, dc] = shape.size.map(|x| x / 2.0);
                let style = (!material.is_empty()).then(|| w.material_style(m, &material).1).flatten();
                let body = if let Some(pr) = &shape.profile {
                    profiled_mullion(w, pr, shape.size, style)
                } else if shape.is_cut() {
                    let set = w.faceset(&shape.tris());
                    if let Some(style) = style {
                        w.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                    }
                    w.tessellated(&[set])
                } else {
                    let profile = w.profile(&[P2(-da, -dc), P2(da, -dc), P2(da, dc), P2(-da, dc)], &[]);
                    w.bodies(&[(profile, -dz, shape.size[1])], &[], style)
                };
                if let Some(x) = shapes.get_mut(p.shape as usize) {
                    *x = Some(body);
                }
                body
            }
        };
        let [along, up, across] = p.centre;
        let f = &l.surface;
        let place = if f.leans() || f.faceted() {
            // On a curved wall's chord, or tilted up a slanted wall's face: its axes in the wall's own frame.
            let (o, ax) = (f.at(along, up, across), f.axes(along, p.turn));
            let local = |v: [f64; 3]| [v[0] * u.0 + v[1] * u.1, -v[0] * u.1 + v[1] * u.0, v[2]];
            let d = local([o[0] - wl.start.0, o[1] - wl.start.1, o[2] - m.own_base(wl)]);
            w.place_tilted(at, (d[0], d[1], d[2]), local(ax[2]), local(ax[0]))
        } else {
            let turned = (p.turn != 0.0).then(|| P2(p.turn.cos(), p.turn.sin()));
            w.place(Some(at), (along, plane + across, up), turned)
        };
        let piece = seen.entry(p.address).and_modify(|n| *n += 1).or_insert(0);
        let global = s(&part_global(w.uid, guid_of_wall, p.address, *piece));
        let name = s(&shape.type_name);
        let part = match shape.kind {
            PartKind::Panel => {
                let part = w.add(format!("IFCPLATE({global},$,{name},$,{name},#{place},#{body},$,.CURTAIN_PANEL.)"));
                w.typed("IFCPLATETYPE", ".CURTAIN_PANEL.", &shape.type_name, part);
                part
            }
            PartKind::Mullion => {
                let part = w.add(format!("IFCMEMBER({global},$,{name},$,{name},#{place},#{body},$,.MULLION.)"));
                w.typed("IFCMEMBERTYPE", ".MULLION.", &shape.type_name, part);
                part
            }
        };
        parts.push(part);
        if !material.is_empty() {
            by_material.entry(material).or_default().push(part);
        }
    }
    // Doors and windows in the wall's panels (ТЗ-082): they fill a cell, so they are `IfcDoor`/`IfcWindow` in the wall's own
    // coordinates, without an opening to void: the panel is gone.
    let host = m.guid(id);
    let mut panel_openings: Vec<u64> = m
        .lookup()
        .referrers(&host)
        .filter_map(|oid| {
            let e = m.elements.get(oid)?;
            let (Element::Door(o) | Element::Window(o)) = e else { return None };
            o.cell?;
            let t = m.opening_dims(e).ok()?;
            let tris: Vec<[P3; 3]> = m.opening_pieces(e).into_iter().flat_map(|p| p.tris).collect();
            if tris.is_empty() {
                return None;
            }
            let set = w.faceset(&tris);
            let body = w.tessellated(&[set]);
            let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
            let name = s(&o.type_name);
            let made = if matches!(e, Element::Door(_)) {
                let ent = w.add(format!(
                    "IFCDOOR({},$,{name},$,{name},#{at},#{body},{},{h},{wd},.DOOR.,.SINGLE_SWING_LEFT.,$)",
                    w.guid(ELEMENT, oid),
                    s(&o.mark),
                    h = real(t.height),
                    wd = real(t.width)
                ));
                w.typed("IFCDOORTYPE", ".DOOR.", &o.type_name, ent);
                ent
            } else {
                let ent = w.add(format!(
                    "IFCWINDOW({},$,{name},$,{name},#{at},#{body},{},{h},{wd},.WINDOW.,.SINGLE_PANEL.,$)",
                    w.guid(ELEMENT, oid),
                    s(&o.mark),
                    h = real(t.height),
                    wd = real(t.width)
                ));
                w.typed("IFCWINDOWTYPE", ".WINDOW.", &o.type_name, ent);
                ent
            };
            Some(made)
        })
        .collect();
    parts.append(&mut panel_openings);
    for (i, (name, parts)) in by_material.iter().enumerate() {
        let material = w.material(m, name);
        w.add(format!(
            "IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{material})",
            s(&guid(w.uid, CURTAIN_MATERIALS, w.part(id, i))),
            refs(parts)
        ));
    }
    if !parts.is_empty() {
        w.add(format!("IFCRELAGGREGATES({},$,$,$,#{ent},({}))", w.guid(PARTS, id), refs(&parts)));
    }
    ent
}

/// A curtain wall part's GlobalId, from a hash of the wall's GUID and the part's address (its kind, column and row), so it
/// lasts while both do. Each is hashed whole: two addresses share one only by a 64-bit hash's chance, never as numbers packed
/// into one's bits did.
fn part_global(uid: u64, wall: u128, address: crate::curtain::Address, piece: u32) -> String {
    use crate::curtain::Address;
    let (kind, column, row) = match address {
        Address::Cell { column, row } => (0, column, row),
        Address::Vertical { column, row } => (1, column, row),
        Address::Horizontal { column, row } => (2, column, row),
        Address::Corner { column, row } => (3, column, row),
        Address::VerticalGrid { column, row } => (4, column, row),
        Address::HorizontalGrid { column, row } => (5, column, row),
        Address::Edge { column, row } => (6, column, row),
    };
    // The first piece's is what a part whole always had.
    let more = if piece == 0 { String::new() } else { format!("/{piece}") };
    guid(uid, CURTAIN_PART, key_of(&format!("{wall:032x}/{kind}/{column}/{row}{more}")))
}

/// A 22-character IFC GlobalId, the same for the same model, role and element on every export.
fn guid(uid: u64, role: u64, id: u64) -> String {
    let hi = mix(uid ^ mix(role.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ id));
    let lo = mix(hi ^ id.rotate_left(17) ^ role);
    compress((u128::from(hi) << 64) | u128::from(lo))
}

/// 128 bits as an IFC GlobalId: 22 base-64 digits, the first carrying the top 2 bits. An element's GUID written so is its
/// GlobalId, as IfcOpenShell's `guid.compress` writes a UUID.
pub fn compress(v: u128) -> String {
    let digit = |shift: u32| char::from(DIGITS[((v >> shift) & 63) as usize]);
    std::iter::once(digit(126)).chain((0..21).rev().map(|i| digit(6 * i))).collect()
}

/// The 128 bits an IFC GlobalId holds; none for one that isn't 22 of its digits, the first at most 3.
pub fn expand(text: &str) -> Option<u128> {
    let b = text.as_bytes();
    if b.len() != 22 {
        return None;
    }
    b.iter()
        .try_fold(0u128, |v, c| {
            let d = DIGITS.iter().position(|x| x == c)? as u128;
            (v >> 122 == 0).then_some((v << 6) | d)
        })
        .filter(|_| DIGITS.iter().position(|x| *x == b[0]).is_some_and(|d| d < 4))
}

/// The model's ports written into `w` (`routing::exchange`): each an `IfcDistributionPort` placed over its owner's storey,
/// its z axis the way out of its owner, nested in its owner's product (in IFC2x3, where only like nests in like, each joined to
/// it by an `IfcRelConnectsPortToElement`); two joined an `IfcRelConnectsPorts`. A port whose owner
/// was not written (`products`) is left out, and so is a pair with one.
fn ports(w: &mut Step, m: &Model, products: &BTreeMap<Id, u64>, storeys: &BTreeMap<Guid, (u64, u64)>) {
    use crate::routing::exchange;
    let ports = exchange::ports(m);
    let key = |p: &exchange::Port| (p.owner << 16) ^ (p.index as u64 & 0xffff);
    let mut ents: Vec<Option<u64>> = Vec::with_capacity(ports.len());
    let mut nested: BTreeMap<Id, Vec<u64>> = BTreeMap::new();
    for p in &ports {
        let (true, Some(&(_, storey))) = (products.contains_key(&p.owner), storeys.get(&p.level)) else {
            ents.push(None);
            continue;
        };
        // Any x square to the way out.
        let across = if p.out[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let x = crate::view3d::unit(crate::view3d::cross(across, p.out));
        let at = w.place_tilted(storey, (p.at[0], p.at[1], p.at[2] - m.elevation(p.level)), p.out, x);
        let ent = w.add(format!(
            "IFCDISTRIBUTIONPORT({},$,'Port {}',$,$,#{at},$,{},{},{})",
            w.guid(PORT, key(p)),
            p.index + 1,
            exchange::ifc_flow(p.flow),
            exchange::ifc_port_type(p.carrier),
            exchange::ifc_system(p.domain.as_deref())
        ));
        match products.get(&p.owner) {
            Some(product) if w.schema == Schema::Ifc2x3 => {
                w.add(format!("IFCRELCONNECTSPORTTOELEMENT({},$,$,$,#{ent},#{product})", w.guid(PORT_NESTS, key(p))));
            }
            _ => nested.entry(p.owner).or_default().push(ent),
        }
        ents.push(Some(ent));
    }
    for (owner, list) in &nested {
        let Some(product) = products.get(owner) else { continue };
        w.add(format!("IFCRELNESTS({},$,$,$,#{product},({}))", w.guid(PORT_NESTS, *owner), refs(list)));
    }
    for (i, j) in exchange::joined(&ports) {
        let (Some(Some(a)), Some(Some(b))) = (ents.get(i), ents.get(j)) else { continue };
        let pair = key(&ports[i]).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ key(&ports[j]);
        w.add(format!("IFCRELCONNECTSPORTS({},$,$,$,#{a},#{b},$)", w.guid(PORT_JOINS, pair)));
    }
}

/// A GUID's 128 bits folded to 64, to seed what an element writes beside itself.
fn fold(g: Guid) -> u64 {
    let v = g.as_u128();
    (v >> 64) as u64 ^ v as u64
}

/// UTC date and time of a Unix time, ISO 8601.
pub(crate) fn utc(secs: u64) -> String {
    // Days to civil date: Howard Hinnant's algorithm.
    let z = (secs / 86_400) as i64 + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    let t = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60)
}

fn refs(ids: &[u64]) -> String {
    ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

struct Step {
    out: String,
    next: u64,
    uid: u64,
    /// Each element's GUID, by its id.
    own: BTreeMap<Id, Guid>,
    /// Shared: the origin placement, +Z, the model's context and its body subcontext.
    world: u64,
    z: u64,
    context: u64,
    body: u64,
    /// Each material written: it, and the surface style its colour shades with.
    materials: BTreeMap<String, (u64, Option<u64>)>,
    /// What goes in each element's `Pset_*Common`: its entity, the set's name and its properties, written once at the end.
    common: BTreeMap<Id, (u64, &'static str, Vec<u64>)>,
    /// The values of the project's parameters that go in a set of another name than its own, by entity and set: written in that
    /// set where the export writes one of the name for the entity, else in a set of their own at the end.
    sets: BTreeMap<(u64, String), (Id, Vec<u64>)>,
    /// The occurrences of each type object, by its key (see `TypeKey`). Written once at the end.
    typed: BTreeMap<TypeKey, TypeBuild>,
    /// The profile definition of each section written, shared by the material profile set of the type that has it and the bodies of
    /// its occurrences.
    sections: BTreeMap<Section, u64>,
    /// What each OmniClass number and title classifies: type objects, else occurrences with none. Written once at the end.
    classified: BTreeMap<(String, String), Vec<u64>>,
    /// The `IfcClassification` of each system by its name, written the first time a family or a parameter asks for it.
    systems: BTreeMap<String, u64>,
    /// The schema written.
    schema: Schema,
    /// IFC2x3's owner history, which every rooted entity there has; 0 in the others, which do without.
    owner: u64,
    /// IFC2x3's map conversion and its CRS, said before there's a project to hold them: each set's name, GlobalId roles and
    /// properties.
    mapped: Vec<(&'static str, (u64, u64), Vec<u64>)>,
}

/// A plant of a planting area's mix as written once: its shape's representation map, and what it is made of.
struct MappedPlant {
    map: u64,
    material: Option<u64>,
}

/// ObjectType of an explicit occurrence cut. Its IfcRelVoidsElement supplies the target.
pub(crate) const PROJECT_VOID: &str = "BIMCraft Cut Geometry";

/// The IFC schema a file is written in: IFC4 (ISO 16739-1:2018); IFC4.3 (ISO 16739-1:2024, `IFC4X3_ADD2`), which IFC4's
/// entities are written in as they are, but for the attributes 4.3 added (a point list's tags, a virtual element's type); or
/// IFC2x3 (ISO/PAS 16739:2005, TC1), for the programs that read nothing newer, which each entity is turned into as it is
/// written (`v2x3`). IFC4.3 also names a board's class anew (`Step::add`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Schema {
    #[default]
    #[serde(rename = "ifc4")]
    Ifc4,
    #[serde(rename = "ifc4x3")]
    Ifc4x3,
    #[serde(rename = "ifc2x3")]
    Ifc2x3,
}

impl Schema {
    /// Its name in a file's `FILE_SCHEMA`.
    pub fn name(self) -> &'static str {
        match self {
            Schema::Ifc4 => "IFC4",
            Schema::Ifc4x3 => "IFC4X3_ADD2",
            Schema::Ifc2x3 => "IFC2X3",
        }
    }

    /// What `Pset_ElectricalDeviceCommon` names a device's current and voltage: `RatedCurrent` and `RatedVoltage`, which IFC2x3
    /// names `NominalCurrent` and `NominalVoltage`.
    fn device_ratings(self) -> [&'static str; 2] {
        match self {
            Schema::Ifc2x3 => ["NominalCurrent", "NominalVoltage"],
            Schema::Ifc4 | Schema::Ifc4x3 => ["RatedCurrent", "RatedVoltage"],
        }
    }

    /// The view its file says it is of: IFC4's design transfer view, IFC2x3's coordination view.
    fn view(self) -> &'static str {
        match self {
            Schema::Ifc2x3 => "CoordinationView_V2.0",
            Schema::Ifc4 | Schema::Ifc4x3 => "DesignTransferView",
        }
    }
}

/// A member's section as its type gives it: `width` and `depth` in mm (a round section is `width` across, so its depth is
/// its width), kept as bits so a section can key a map.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Section {
    width: u64,
    depth: u64,
    round: bool,
    profile: Option<(crate::profiles::GeometryKey, String)>,
}

impl std::fmt::Debug for Section {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("Section");
        out.field("width", &self.width).field("depth", &self.depth).field("round", &self.round);
        if let Some(profile) = &self.profile {
            out.field("profile", profile);
        }
        out.finish()
    }
}

impl Section {
    fn new(width: f64, depth: f64, round: bool) -> Section {
        Section { width: width.to_bits(), depth: if round { width } else { depth }.to_bits(), round, profile: None }
    }

    fn with_profile(mut self, profile: Option<&crate::model::Profile>) -> Self {
        self.profile = profile.map(|p| (p.geometry_key(), p.name.clone()));
        self
    }

    fn width(&self) -> f64 {
        f64::from_bits(self.width)
    }

    fn depth(&self) -> f64 {
        f64::from_bits(self.depth)
    }
}

/// What a type object's material profile set holds: its section, and the name of its material (empty for none: a column's type
/// has no material).
type Member = (Section, String);

/// A type object's key: its IFC class, what comes ahead of and after its predefined type (each with its comma), its name and, for
/// a beam's, column's or footing's, its member (two types of one name and two sections are two type objects).
type TypeKey = (String, String, String, String, Option<Member>, Option<(String, Option<u64>)>);

/// A type object as the export builds it: the predefined type its occurrences share, their ids, and which of them use its
/// material profile set by each cardinal point.
struct TypeBuild {
    family_props: Option<Vec<family_metadata::Property>>,
    /// Whether those are every value the family's type declares, not only its words.
    family_whole: bool,
    predefined: String,
    occurrences: Vec<u64>,
    usages: BTreeMap<u8, Vec<u64>>,
    /// The OmniClass number and title its family has, which the type object is classified by.
    omniclass: Option<(String, String)>,
}

/// The cardinal point (IFC4's `IfcCardinalPointReference`) a beam is placed by: its `justify` line, the top (8), the middle (5)
/// or the bottom (2) of its section, which an upright one, with no top or bottom, has in the middle.
fn cardinal_point(justify: crate::model::Justify, upright: bool) -> u8 {
    use crate::model::Justify;
    match justify {
        _ if upright => 5,
        Justify::Top => 8,
        Justify::Centre => 5,
        Justify::Bottom => 2,
    }
}

impl Step {
    /// Writes `#n=ENTITY;` and returns n. `entity` is IFC4's; in IFC2x3 it is written as that has it (`v2x3::downgrade`),
    /// a styled item's styles in the assignment they go in there.
    fn add(&mut self, entity: impl AsRef<str>) -> u64 {
        let entity = entity.as_ref();
        // IFC4.3 deprecates IFC4's `IfcElectricDistributionBoard` and its type for `IfcDistributionBoard`, of the same attributes.
        if let Some(rest) = entity.strip_prefix("IFCELECTRICDISTRIBUTIONBOARD").filter(|_| self.schema == Schema::Ifc4x3) {
            return self.write(&format!("IFCDISTRIBUTIONBOARD{rest}"));
        }
        if self.schema != Schema::Ifc2x3 {
            return self.write(entity);
        }
        if let Some(("IFCSTYLEDITEM", [item, styles, name])) = v2x3::split(entity).as_ref().map(|(n, a)| (*n, a.as_slice())) {
            let assignment = self.write(&format!("IFCPRESENTATIONSTYLEASSIGNMENT({styles})"));
            return self.write(&format!("IFCSTYLEDITEM({item},(#{assignment}),{name})"));
        }
        let entity = v2x3::downgrade(entity, self.owner);
        self.write(&entity)
    }

    /// Writes `#n=ENTITY;` as it is and returns n.
    fn write(&mut self, entity: &str) -> u64 {
        self.next += 1;
        let _ = writeln!(self.out, "#{}={};", self.next, entity);
        self.next
    }

    /// Where the file's coordinates lie on a map: the projected CRS (its name, description, geodetic datum, vertical datum,
    /// projection and zone, in `unit`) and the conversion of the context `ctx` to it (eastings, northings, height, the x
    /// axis's abscissa and ordinate, scale). IFC2x3 has neither entity, so there they are the project's `ePSet_ProjectedCRS`
    /// and `ePSet_MapConversion`, as buildingSMART's guide to georeferencing has them, with the same values; `project` is
    /// none while it isn't written yet.
    /// The map conversion: `conversion` its eastings, northings, height and x axis, `(unit, grid)` its scale, the file's unit to
    /// the map's and the ground-to-grid factor.
    fn map_conversion(&mut self, ctx: u64, project: Option<u64>, crs: [String; 6], unit: u64, at: [String; 5], (k, grid): (f64, f64)) {
        // IFC4.3's Scale is the unit's alone and its factors the grid's, in plan only, so heights stay true (FactorZ 1); IFC4 has
        // one Scale for all three, which carries both.
        if self.schema == Schema::Ifc4x3 {
            let target = self.add(format!("IFCPROJECTEDCRS({},#{unit})", crs.join(",")));
            let g = ratio(grid);
            self.add(format!("IFCMAPCONVERSIONSCALED(#{ctx},#{target},{},{},{g},{g},1.)", at.join(","), ratio(k)));
            return;
        }
        let [e, n, h, xa, xo] = at;
        let conversion = [e, n, h, xa, xo, ratio(k * grid)];
        if self.schema != Schema::Ifc2x3 {
            let target = self.add(format!("IFCPROJECTEDCRS({},#{unit})", crs.join(",")));
            self.add(format!("IFCMAPCONVERSION(#{ctx},#{target},{})", conversion.join(",")));
            return;
        }
        let named = |w: &mut Step, names: [(&str, &str); 6], values: [String; 6]| -> Vec<u64> {
            names
                .iter()
                .zip(values)
                .filter(|(_, v)| v != "$")
                .map(|((name, kind), v)| w.add(format!("IFCPROPERTYSINGLEVALUE('{name}',$,{kind}({v}),$)")))
                .collect()
        };
        let crs_names = [
            ("Name", "IFCLABEL"),
            ("Description", "IFCTEXT"),
            ("GeodeticDatum", "IFCIDENTIFIER"),
            ("VerticalDatum", "IFCIDENTIFIER"),
            ("MapProjection", "IFCIDENTIFIER"),
            ("MapZone", "IFCIDENTIFIER"),
        ];
        let conversion_names = [
            ("Eastings", "IFCLENGTHMEASURE"),
            ("Northings", "IFCLENGTHMEASURE"),
            ("OrthogonalHeight", "IFCLENGTHMEASURE"),
            ("XAxisAbscissa", "IFCREAL"),
            ("XAxisOrdinate", "IFCREAL"),
            ("Scale", "IFCREAL"),
        ];
        let crs = named(self, crs_names, crs);
        let conversion = named(self, conversion_names, conversion);
        self.mapped.push(("ePSet_ProjectedCRS", (CRS, CRS_DEFINES), crs));
        self.mapped.push(("ePSet_MapConversion", (MAP, MAP_DEFINES), conversion));
        if let Some(project) = project {
            self.map_sets(project);
        }
    }

    /// The sets `map_conversion` is holding for `project`, written on it.
    fn map_sets(&mut self, project: u64) {
        for (name, roles, props) in std::mem::take(&mut self.mapped) {
            self.define(project, name, &props, roles, 0);
        }
    }

    /// The GlobalId of what plays `role` for `id`: an element's or a storey's own is its GUID; what else an element writes
    /// (its openings, its parts, its relations) is made from its GUID too, so a new id changes none of them.
    fn guid(&self, role: u64, id: u64) -> String {
        match self.own.get(&id) {
            Some(g) if role == ELEMENT || role == STOREY => s(&compress(g.as_u128())),
            Some(g) => s(&guid(self.uid, role, fold(*g))),
            None => s(&guid(self.uid, role, id)),
        }
    }

    /// A tool opening is placed in the axes of the product whose material it removes.
    fn project_opening(&mut self, host: (Id, u64, u64), by: Id, items: &[u64], explicit: bool) {
        let (id, product, placement) = host;
        let shape = self.tessellated(items);
        let at = self.place(Some(placement), (0.0, 0.0, 0.0), None);
        let key = mix(by) ^ id;
        let kind = if explicit { s(PROJECT_VOID) } else { "$".into() };
        let opening =
            self.add(format!("IFCOPENINGELEMENT({},$,'Opening',$,{kind},#{at},#{shape},'{by}',.OPENING.)", self.guid(FACE_OPENING, key)));
        self.add(format!("IFCRELVOIDSELEMENT({},$,$,$,#{product},#{opening})", self.guid(FACE_VOIDS, key)));
    }

    /// A wall's reveal `r` as a recess in it (`host` its product and placement), its body `item`: known by its own GUID, so
    /// it is the same opening in the next file.
    fn recess(&mut self, (product, placement): (u64, u64), r: &walls::sweeps::reveals::WallReveal, item: u64) {
        let shape = self.tessellated(&[item]);
        let at = self.place(Some(placement), (0.0, 0.0, 0.0), None);
        let (id, voids) = (s(&compress(r.guid.as_u128())), self.guid(REVEAL_VOIDS, fold(r.guid)));
        let name = s(&format!("{} : {}", r.profile, r.type_name));
        let opening = self.add(format!("IFCOPENINGELEMENT({id},$,{name},$,'RECESS',#{at},#{shape},'{}',.RECESS.)", r.id));
        self.add(format!("IFCRELVOIDSELEMENT({voids},$,$,$,#{product},#{opening})"));
    }

    /// An opening on a component with shared parts belongs to each product whose own closed mesh it cuts.
    fn aggregate_openings<'a>(
        &mut self,
        product: (Id, u64, u64),
        pieces: impl Iterator<Item = &'a Piece>,
        tools: &[(Id, Vec<Vec<[P3; 3]>>)],
        meter: &mut crate::csg::Meter,
    ) {
        if tools.is_empty() {
            return;
        }
        let solids: Vec<_> = pieces
            .filter_map(|p| {
                let volume = crate::project_geometry::occupied(&p.tris)?;
                let mut tris = p.tris.clone();
                if volume < 0.0 {
                    tris.iter_mut().for_each(|t| t.swap(1, 2));
                }
                Some(tris)
            })
            .collect();
        for (by, voids) in tools {
            let items: Vec<_> = voids
                .iter()
                .filter(|v| solids.iter().any(|mesh| crate::view3d::removes_material(mesh, v, meter)))
                .map(|v| self.faceset(v))
                .collect();
            if !items.is_empty() {
                self.project_opening(product, *by, &items, true);
            }
        }
    }

    /// The GlobalId of the project, the site or the building (`role`): the one the file it was read from gave it, else its own.
    fn spatial(&self, role: u64, kept: Option<Guid>) -> String {
        kept.map_or_else(|| self.guid(role, 0), |g| s(&compress(g.as_u128())))
    }

    /// Shared nested instance `n` (element `id`, T6b) of a component, at its parent-relative placement: an element of its own of its
    /// family's class, named by its family and type, placed with its host, its body `pieces` (in the host's axes) styled in
    /// their materials. Its whole aggregates it.
    fn nested_part(
        &mut self,
        m: &Model,
        id: Id,
        n: &crate::nested_elements::NestedElement,
        pieces: &[&Piece],
        at: u64,
        family: Option<&crate::family::Family>,
    ) -> u64 {
        let mut items = Vec::new();
        let mut made_of: Vec<u64> = Vec::new();
        for piece in pieces {
            let set = self.faceset(&piece.tris);
            if !piece.material.trim().is_empty() {
                let (material, style) = self.material_style(m, piece.material.trim());
                if let Some(style) = style {
                    self.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                }
                if !made_of.contains(&material) {
                    made_of.push(material);
                }
            }
            items.push(set);
        }
        let shape = if items.is_empty() { "$".to_string() } else { format!("#{}", self.tessellated(&items)) };
        let (entity, kind, object_type) = match family {
            Some(f) => f.ifc(),
            None => ("IFCBUILDINGELEMENTPROXY".into(), ".NOTDEFINED.".into(), None),
        };
        let name = s(&format!("{}:{}", n.family, n.type_name));
        let object = object_type.map_or_else(|| name.clone(), |o| s(&o));
        let tail = classes::class(&entity).map_or_else(|| format!(",{kind}"), |c| classes::fill(c.1, &kind));
        let ent = self.add(format!("{entity}({},$,{name},$,{object},#{at},{shape},'{id}'{tail})", self.guid(ELEMENT, id)));
        if let [one] = made_of.as_slice() {
            self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{one})", self.guid(COMPONENT_MATERIALS, id)));
        }
        ent
    }

    /// Part `i` of element `id`, for its GlobalId.
    fn part(&self, id: Id, i: usize) -> u64 {
        mix(self.own.get(&id).map_or(id, |g| fold(*g))).wrapping_add(i as u64)
    }

    /// A property of `kind` (an IFC measure or value type) whose value is `value` as STEP writes it.
    fn typed_property(&mut self, name: &str, kind: &str, value: &str) -> u64 {
        self.add(format!("IFCPROPERTYSINGLEVALUE({},$,{kind}({value}),$)", s(name)))
    }

    /// A text property, `note` describing it.
    fn text_property(&mut self, name: &str, note: Option<&str>, value: &str) -> u64 {
        let note = note.map_or_else(|| "$".to_string(), s);
        self.add(format!("IFCPROPERTYSINGLEVALUE({},{note},IFCTEXT({}),$)", s(name), s(value)))
    }

    /// A property set `name` of `props` for `ent`, and the project parameters' values that go in it; its GlobalIds from
    /// `(set, relation)` and `key`.
    fn define(&mut self, ent: u64, name: &str, props: &[u64], (set, relation): (u64, u64), key: u64) {
        let props = match self.sets.remove(&(ent, name.to_string())) {
            Some((_, more)) => [props, &more].concat(),
            None => props.to_vec(),
        };
        let set = self.property_set(name, &props, set, key);
        self.add(format!("IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{ent}),#{set})", self.guid(relation, key)));
    }

    fn property_set(&mut self, name: &str, props: &[u64], role: u64, key: u64) -> u64 {
        self.add(format!("IFCPROPERTYSET({},$,{},$,({}))", self.guid(role, key), s(name), refs(props)))
    }

    /// A plant's parameters as properties, each that has a value: a text as it reads, a list its items joined, a range its two
    /// ends.
    fn plant_properties(&mut self, params: &[crate::plants::params::Param]) -> Vec<u64> {
        let mut props = Vec::new();
        for p in params.iter().filter(|p| !p.value.is_null()) {
            let name = p.name.replace(' ', "");
            let prop = match &p.value {
                Value::Number(n) => self.typed_property(&name, "IFCREAL", &real(n.as_f64().unwrap_or(0.0))),
                Value::String(t) => self.text_property(&name, None, t),
                Value::Array(a) => {
                    let items: Vec<String> = a.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect();
                    self.text_property(&name, None, &items.join(if a.iter().all(Value::is_number) { " " } else { ", " }))
                }
                other => self.text_property(&name, None, &other.to_string()),
            };
            props.push(prop);
        }
        props
    }

    /// Says `ent` is an occurrence of the type object `class` (with its `predefined` type) named `name`.
    fn typed(&mut self, class: &str, predefined: &str, name: &str, ent: u64) {
        self.typed_with(class, "", predefined, "", name, ent);
    }

    /// As `typed`, for a type with attributes beside its PredefinedType: `before` it and `after` it, each with its comma (a
    /// furniture type's assembly place comes before; a door's operation after). Occurrences whose predefined types differ make
    /// their type's NOTDEFINED: a roof type is flat only when every roof of it is. An empty `predefined` is a class that has none.
    fn typed_with(&mut self, class: &str, before: &str, predefined: &str, after: &str, name: &str, ent: u64) {
        let key = (class.to_string(), before.to_string(), after.to_string(), name.to_string(), None, None);
        self.build(key, predefined).occurrences.push(ent);
    }

    /// As `typed`, for a beam, a column or a footing: its type holds `member` (its section and material) as a material profile
    /// set, and `ent` uses that set, placed by `cardinal` (an `IfcCardinalPointReference`).
    fn typed_member(&mut self, class: &str, predefined: &str, name: &str, member: Member, cardinal: u8, ent: u64) {
        let key = (class.to_string(), String::new(), String::new(), name.to_string(), Some(member), None);
        let build = self.build(key, predefined);
        build.occurrences.push(ent);
        build.usages.entry(cardinal).or_default().push(ent);
    }

    /// The type object `key`'s build, new with `predefined`; occurrences whose predefined types differ make it NOTDEFINED.
    fn build(&mut self, key: TypeKey, predefined: &str) -> &mut TypeBuild {
        let build = self.typed.entry(key).or_insert_with(|| TypeBuild {
            predefined: predefined.to_string(),
            occurrences: Vec::new(),
            usages: BTreeMap::new(),
            omniclass: None,
            family_props: None,
            family_whole: false,
        });
        if build.predefined != predefined {
            build.predefined = ".NOTDEFINED.".into();
        }
        build
    }

    /// Writes each type object once, with its `IfcRelDefinesByType` to its occurrences and, for a beam's, column's or footing's,
    /// its material profile set (one `IfcMaterialProfile`: its material and its section) with the `IfcMaterialProfileSetUsage`
    /// its occurrences use, one for each cardinal point. All the GlobalIds come from the class, the name and the member, so they
    /// are the same on every export.
    fn write_types(&mut self, m: &Model) {
        for ((class, before, after, name, member, family), TypeBuild { predefined, occurrences, usages, omniclass, family_props, .. }) in
            std::mem::take(&mut self.typed)
        {
            let member_text = member.as_ref().map(|x| format!("{x:?}")).unwrap_or_default();
            let mut key = name
                .bytes()
                .chain(class.bytes())
                .chain(member_text.bytes())
                .fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
            // The ordinary family label splits at its first colon. Qualify other boundaries (or a
            // project type with a literal colon) from the name itself, independent of the other
            // types exported today. An independently embedded definition retains its own key.
            match &family {
                Some((family_name, variant)) => {
                    if family_name.contains(':') {
                        key = mix(key ^ key_of(family_name) ^ 0x6661_6d69_6c79);
                    }
                    if let Some(variant) = variant {
                        key = mix(key ^ variant);
                    }
                }
                None if member.is_none() && name.contains(':') => key = mix(key ^ 0x0070_726f_6a65_6374),
                _ => {}
            }
            // Six attributes after the name (description to element type), then `before`, the predefined type and `after`.
            let sets = self.family_type_sets(key, family_props.as_deref().unwrap_or_default());
            let predefined = if predefined.is_empty() { predefined } else { format!(",{predefined}") };
            // IFC2x3 has no profile sets, and no type object for some classes (a roof's, a footing's): a member's material is
            // its occurrences' own there, and its section is in their bodies alone.
            if self.schema == Schema::Ifc2x3 {
                if v2x3::has_type(&class) {
                    let kind =
                        self.add(format!("{class}({},$,{},$,$,{sets},$,$,${before}{predefined}{after})", self.guid(TYPES, key), s(&name)));
                    self.add(format!("IFCRELDEFINESBYTYPE({},$,$,$,({}),#{kind})", self.guid(TYPE_DEFINES, key), refs(&occurrences)));
                    if let Some(o) = omniclass {
                        self.classified.entry(o).or_default().push(kind);
                    }
                }
                if let Some((_, material)) = member.filter(|(_, material)| !material.is_empty()) {
                    let material = self.material(m, &material);
                    self.add(format!(
                        "IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{material})",
                        self.guid(USAGE_MATERIALS, key),
                        refs(&occurrences)
                    ));
                }
                continue;
            }
            let kind = self.add(format!("{class}({},$,{},$,$,{sets},$,$,${before}{predefined}{after})", self.guid(TYPES, key), s(&name)));
            self.add(format!("IFCRELDEFINESBYTYPE({},$,$,$,({}),#{kind})", self.guid(TYPE_DEFINES, key), refs(&occurrences)));
            if let Some(o) = omniclass {
                self.classified.entry(o).or_default().push(kind);
            }
            let Some((section, material)) = member else { continue };
            let profile = self.section_profile(section);
            let material = if material.is_empty() { "$".to_string() } else { format!("#{}", self.material(m, &material)) };
            let entry = self.add(format!("IFCMATERIALPROFILE({},$,{material},#{profile},$,$)", s(&name)));
            let set = self.add(format!("IFCMATERIALPROFILESET({},$,(#{entry}),$)", s(&name)));
            self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{kind}),#{set})", self.guid(TYPE_MATERIALS, key)));
            for (cardinal, users) in usages {
                let usage = self.add(format!("IFCMATERIALPROFILESETUSAGE(#{set},{cardinal},$)"));
                let relation = self.guid(USAGE_MATERIALS, key.wrapping_add(u64::from(cardinal)));
                self.add(format!("IFCRELASSOCIATESMATERIAL({relation},$,$,$,({}),#{usage})", refs(&users)));
            }
        }
    }

    /// OmniClass, once, as the `IfcClassification` its references are of, and each number and title as an
    /// `IfcClassificationReference` associated with what it classifies. The GlobalIds follow the number and the title.
    fn write_classifications(&mut self) {
        let classified = std::mem::take(&mut self.classified);
        if classified.is_empty() {
            return;
        }
        let system = self.classification("OmniClass", None);
        for ((number, title), objects) in classified {
            let key = number
                .bytes()
                .chain([0])
                .chain(title.bytes())
                .fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
            let name = if title.is_empty() { "$".to_string() } else { s(&title) };
            let reference = self.add(format!("IFCCLASSIFICATIONREFERENCE($,{},{name},#{system},$,$)", s(&number)));
            self.add(format!("IFCRELASSOCIATESCLASSIFICATION({},$,$,$,({}),#{reference})", self.guid(CLASSIFIES, key), refs(&objects)));
        }
    }

    /// The `IfcClassification` named `system`, one for each name whichever writer asks first; `edition` is the first asker's.
    fn classification(&mut self, system: &str, edition: Option<&str>) -> u64 {
        self.classification_by(system, None, edition)
    }

    /// [`Step::classification`], with its publisher (`Source`) where the first asker knows it.
    fn classification_by(&mut self, system: &str, source: Option<&str>, edition: Option<&str>) -> u64 {
        if let Some(&written) = self.systems.get(system) {
            return written;
        }
        // IFC2x3 requires both labels. An empty label preserves an unspecified edition or publisher.
        let (source, edition) = if self.schema == Schema::Ifc2x3 {
            let source = source.or_else(|| crate::classification::known_system(system).map(|def| def.publisher));
            (s(source.unwrap_or_default()), s(edition.unwrap_or_default()))
        } else {
            (source.map_or_else(|| "$".to_string(), s), edition.map_or_else(|| "$".to_string(), s))
        };
        let written = self.add(format!("IFCCLASSIFICATION({source},{edition},$,{},$,$,$)", s(system)));
        self.systems.insert(system.to_string(), written);
        written
    }

    /// Quantity set `name` of `(name, kind, value)` for `ent`: kind `LENGTH` in mm, `AREA` in m², `VOLUME` in m³, `WEIGHT` in kg.
    fn quantities(&mut self, ent: u64, name: &str, values: &[(&str, &str, f64)], key: u64) {
        let qs: Vec<u64> = values.iter().map(|(n, kind, v)| self.add(format!("IFCQUANTITY{kind}({},$,$,{},$)", s(n), real(*v)))).collect();
        let set = self.add(format!("IFCELEMENTQUANTITY({},$,{},$,$,({}))", self.guid(QUANTITIES, key), s(name), refs(&qs)));
        self.add(format!("IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{ent}),#{set})", self.guid(QUANTITY_DEFINES, key)));
    }

    /// A material by name, written once; one the library has, with its colour, for viewers to
    /// shade it in.
    fn material(&mut self, m: &Model, name: &str) -> u64 {
        self.material_style(m, name).0
    }

    /// A material by name, written once, and the surface style its colour shades with.
    fn material_style(&mut self, m: &Model, name: &str) -> (u64, Option<u64>) {
        if let Some(&written) = self.materials.get(name) {
            return written;
        }
        let id = self.add(format!("IFCMATERIAL({},$,$)", s(name)));
        let style = m.materials.get(name).map(|x| {
            // How see-through the material is, 0 for opaque to 1 for clear; none for an opaque one.
            let clear = if x.transparency == 0 { "$".to_string() } else { real(f64::from(x.transparency.min(100)) / 100.0) };
            let style = self.surface_style(&s(name), x.color, &clear);
            let item = self.add(format!("IFCSTYLEDITEM($,(#{style}),$)"));
            let rep = self.add(format!("IFCSTYLEDREPRESENTATION(#{},'Style','Material',(#{item}))", self.context));
            self.add(format!("IFCMATERIALDEFINITIONREPRESENTATION($,$,(#{rep}),#{id})"));
            if self.schema != Schema::Ifc2x3 {
                if x.density > 0.0 {
                    let prop = self.add(format!("IFCPROPERTYSINGLEVALUE('MassDensity',$,IFCMASSDENSITYMEASURE({}),$)", real(x.density)));
                    self.add(format!("IFCMATERIALPROPERTIES('Pset_MaterialCommon',$,(#{prop}),#{id})"));
                }
                let mut custom = Vec::new();
                if let Some(grade) = x.grade.as_deref().filter(|g| !g.is_empty()) {
                    custom.push(self.add(format!("IFCPROPERTYSINGLEVALUE('Grade',$,IFCLABEL({}),$)", s(grade))));
                }
                if x.mass_per_m2 > 0.0 {
                    custom.push(self.add(format!("IFCPROPERTYSINGLEVALUE('MassPerArea',$,IFCREAL({}),$)", real(x.mass_per_m2))));
                }
                if !custom.is_empty() {
                    let list = custom.iter().map(|p| format!("#{p}")).collect::<Vec<_>>().join(",");
                    self.add(format!("IFCMATERIALPROPERTIES('BIMCraft_Material',$,({list}),#{id})"));
                }
            }
            style
        });
        self.materials.insert(name.to_string(), (id, style));
        (id, style)
    }

    /// A surface style named `name` (a STEP string, or `$` for none) that shades in `rgb`, `clear` how see-through (`$`
    /// for opaque).
    fn surface_style(&mut self, name: &str, rgb: [u8; 3], clear: &str) -> u64 {
        let [r, g, b] = rgb.map(|c| real(f64::from(c) / 255.0));
        let colour = self.add(format!("IFCCOLOURRGB($,{r},{g},{b})"));
        let shading = self.add(format!("IFCSURFACESTYLESHADING(#{colour},{clear})"));
        self.add(format!("IFCSURFACESTYLE({name},.BOTH.,(#{shading}))"))
    }

    /// A closed surface of triangles, each corner written once.
    fn faceset(&mut self, tris: &[[P3; 3]]) -> u64 {
        let mut index: BTreeMap<[i64; 3], usize> = BTreeMap::new();
        let mut pts: Vec<P3> = Vec::new();
        let mut faces = Vec::new();
        for t in tris {
            let corners: Vec<usize> = t
                .iter()
                .map(|p| {
                    *index.entry(p.map(|x| (x * 1e3).round() as i64)).or_insert_with(|| {
                        pts.push(*p);
                        pts.len()
                    })
                })
                .collect();
            if let [a, b, c] = corners[..]
                && a != b
                && b != c
                && a != c
            {
                faces.push([a, b, c]);
            }
        }
        // IFC2x3 has no face sets: the triangles are the faces of a closed shell, each corner a point written once.
        if self.schema == Schema::Ifc2x3 {
            let points: Vec<u64> =
                pts.iter().map(|p| self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(p[0]), real(p[1]), real(p[2])))).collect();
            let faces: Vec<u64> = faces
                .iter()
                .map(|face| {
                    let corners: Vec<u64> = face.iter().filter_map(|i| points.get(i - 1).copied()).collect();
                    let lp = self.add(format!("IFCPOLYLOOP(({}))", refs(&corners)));
                    let bound = self.add(format!("IFCFACEOUTERBOUND(#{lp},.T.)"));
                    self.add(format!("IFCFACE((#{bound}))"))
                })
                .collect();
            let shell = self.add(format!("IFCCLOSEDSHELL(({}))", refs(&faces)));
            return self.add(format!("IFCFACETEDBREP(#{shell})"));
        }
        let faces: Vec<String> = faces.iter().map(|[a, b, c]| format!("({a},{b},{c})")).collect();
        let coords: Vec<String> = pts.iter().map(|p| format!("({},{},{})", real(p[0]), real(p[1]), real(p[2]))).collect();
        // IFC4.3's has its points' tags after them, none here.
        let tags = if self.schema == Schema::Ifc4x3 { ",$" } else { "" };
        let list = self.add(format!("IFCCARTESIANPOINTLIST3D(({}){tags})", coords.join(",")));
        self.add(format!("IFCTRIANGULATEDFACESET(#{list},$,.T.,({}),$)", faces.join(",")))
    }

    /// An open surface of `tris`, each corner written once: a face set that is not closed, or in IFC2x3, which has none,
    /// a surface model of one open shell.
    fn surface(&mut self, tris: &[[P3; 3]]) -> u64 {
        let mut index: BTreeMap<[i64; 3], usize> = BTreeMap::new();
        let mut pts: Vec<P3> = Vec::new();
        let mut faces: Vec<[usize; 3]> = Vec::new();
        for tri in tris {
            let corners = tri.map(|p| {
                let next = pts.len() + 1;
                *index.entry(p.map(|v| (v * 1000.0).round() as i64)).or_insert_with(|| {
                    pts.push(p);
                    next
                })
            });
            if corners[0] != corners[1] && corners[1] != corners[2] && corners[0] != corners[2] {
                faces.push(corners);
            }
        }
        if self.schema == Schema::Ifc2x3 {
            let points: Vec<u64> =
                pts.iter().map(|p| self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(p[0]), real(p[1]), real(p[2])))).collect();
            let faces: Vec<u64> = faces
                .iter()
                .map(|face| {
                    let corners: Vec<u64> = face.iter().filter_map(|i| points.get(i - 1).copied()).collect();
                    let lp = self.add(format!("IFCPOLYLOOP(({}))", refs(&corners)));
                    let bound = self.add(format!("IFCFACEOUTERBOUND(#{lp},.T.)"));
                    self.add(format!("IFCFACE((#{bound}))"))
                })
                .collect();
            let shell = self.add(format!("IFCOPENSHELL(({}))", refs(&faces)));
            return self.add(format!("IFCSHELLBASEDSURFACEMODEL((#{shell}))"));
        }
        let faces: Vec<String> = faces.iter().map(|[a, b, c]| format!("({a},{b},{c})")).collect();
        let coords: Vec<String> = pts.iter().map(|p| format!("({},{},{})", real(p[0]), real(p[1]), real(p[2]))).collect();
        let tags = if self.schema == Schema::Ifc4x3 { ",$" } else { "" };
        let list = self.add(format!("IFCCARTESIANPOINTLIST3D(({}){tags})", coords.join(",")));
        self.add(format!("IFCTRIANGULATEDFACESET(#{list},$,.F.,({}),$)", faces.join(",")))
    }

    /// What a representation of `faceset`s is: a tessellation, or IFC2x3's B-reps.
    fn meshed(&self) -> &'static str {
        if self.schema == Schema::Ifc2x3 { "'Brep'" } else { "'Tessellation'" }
    }

    /// The material a product is made of, where it is of several (`name` the set's, a STEP string): IFC4's constituent set,
    /// IFC2x3's list.
    fn made_of(&mut self, name: &str, materials: &[u64]) -> u64 {
        if self.schema == Schema::Ifc2x3 {
            return self.add(format!("IFCMATERIALLIST(({}))", refs(materials)));
        }
        let parts: Vec<u64> = materials.iter().map(|x| self.add(format!("IFCMATERIALCONSTITUENT($,$,#{x},$,$)"))).collect();
        self.add(format!("IFCMATERIALCONSTITUENTSET({name},$,({}))", refs(&parts)))
    }

    /// A body of tessellated `items`, the closed face sets.
    fn tessellated(&mut self, items: &[u64]) -> u64 {
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{},({}))", self.body, self.meshed(), refs(items)));
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    }

    /// The shape of the plants of `share` of a planting area's or a hedge's mix, on `level`, written once to be placed for each ([`Writer::mapped`]), and
    /// what they are made of. None for a family that has no solid.
    fn mapped_plant(&mut self, m: &Model, level: Guid, share: &crate::model::PlantShare) -> Option<MappedPlant> {
        let pieces = m.component_family_pieces(&crate::site::planting::one(m, level, share));
        let (mut items, mut made_of) = (Vec::new(), Vec::new());
        for piece in &pieces {
            let set = self.faceset(&piece.tris);
            if !piece.material.trim().is_empty() {
                let (material, style) = self.material_style(m, piece.material.trim());
                if let Some(style) = style {
                    self.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                }
                if !made_of.contains(&material) {
                    made_of.push(material);
                }
            }
            items.push(set);
        }
        if items.is_empty() {
            return None;
        }
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{},({}))", self.body, self.meshed(), refs(&items)));
        let zero = self.axes((0.0, 0.0, 0.0), None);
        let map = self.add(format!("IFCREPRESENTATIONMAP(#{zero},#{rep})"));
        let material = match made_of.as_slice() {
            [] => None,
            [one] => Some(*one),
            many => Some(self.made_of(&s(&format!("{}:{}", share.family, share.type_name)), many)),
        };
        Some(MappedPlant { map, material })
    }

    /// A body that is the shape of representation map `map`, as it is.
    fn mapped(&mut self, map: u64) -> u64 {
        let zero = self.add("IFCCARTESIANPOINT((0.,0.,0.))");
        let as_is = self.add(format!("IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#{zero},$,$)"));
        let item = self.add(format!("IFCMAPPEDITEM(#{map},#{as_is})"));
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','MappedRepresentation',(#{item}))", self.body));
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    }

    fn point(&mut self, p: P2) -> u64 {
        self.add(format!("IFCCARTESIANPOINT(({},{}))", real(p.0), real(p.1)))
    }

    /// Axes at `(x, y, z)` with the x axis along `dir`.
    fn axes(&mut self, (x, y, z): (f64, f64, f64), dir: Option<P2>) -> u64 {
        let o = self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(x), real(y), real(z)));
        match dir {
            Some(d) => {
                let d = self.add(format!("IFCDIRECTION(({},{},0.))", ratio(d.0), ratio(d.1)));
                self.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{},#{d})", self.z))
            }
            None => self.add(format!("IFCAXIS2PLACEMENT3D(#{o},$,$)")),
        }
    }

    /// A placement at `xyz` with its z axis along `z` and its x axis along `x`, relative to `to`: a component tilted with its
    /// work plane.
    fn place_tilted(&mut self, to: u64, (x0, y0, z0): (f64, f64, f64), z: [f64; 3], x: [f64; 3]) -> u64 {
        let o = self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(x0), real(y0), real(z0)));
        let axis = self.add(format!("IFCDIRECTION(({},{},{}))", ratio(z[0]), ratio(z[1]), ratio(z[2])));
        let along = self.add(format!("IFCDIRECTION(({},{},{}))", ratio(x[0]), ratio(x[1]), ratio(x[2])));
        let a = self.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{axis},#{along})"));
        self.add(format!("IFCLOCALPLACEMENT(#{to},#{a})"))
    }

    /// A placement at `xyz` with its x axis along `dir`, relative to `to` (none = the world).
    fn place(&mut self, to: Option<u64>, xyz: (f64, f64, f64), dir: Option<P2>) -> u64 {
        let a = self.axes(xyz, dir);
        let to = to.map_or_else(|| "$".to_string(), |t| format!("#{t}"));
        self.add(format!("IFCLOCALPLACEMENT({to},#{a})"))
    }

    /// A closed polyline through `ring`.
    fn polyline(&mut self, ring: &[P2]) -> u64 {
        let mut pts: Vec<u64> = ring.iter().map(|p| self.point(*p)).collect();
        pts.extend(pts.first().copied());
        self.add(format!("IFCPOLYLINE(({}))", refs(&pts)))
    }

    /// A rectangle `size` big centred on `centre`, as a profile.
    fn rectangle(&mut self, centre: P2, size: P2) -> u64 {
        let c = self.point(centre);
        let at = self.add(format!("IFCAXIS2PLACEMENT2D(#{c},$)"));
        self.add(format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,#{at},{},{})", real(size.0), real(size.1)))
    }

    /// The profile definition of `section` (a circle of half its width, or a rectangle, centred on the origin), written once: the
    /// material profile set of a type and the bodies of its occurrences share it.
    fn section_profile(&mut self, section: Section) -> u64 {
        if let Some(&written) = self.sections.get(&section) {
            return written;
        }
        let profile = if let Some((key, name)) = &section.profile {
            self.section(&key.profile(), name, (section.width(), section.depth()))
        } else if section.round {
            let c = self.point(P2(0.0, 0.0));
            let centre = self.add(format!("IFCAXIS2PLACEMENT2D(#{c},$)"));
            self.add(format!("IFCCIRCLEPROFILEDEF(.AREA.,$,#{centre},{})", real(section.width() / 2.0)))
        } else {
            self.rectangle(P2(0.0, 0.0), P2(section.width(), section.depth()))
        };
        self.sections.insert(section, profile);
        profile
    }

    /// A steel section `width` by `depth` as IFC's parameterized profile of its shape, named `name`, centred on the box round
    /// it, as BIMCraft's are; a turned one's axes turned half round.
    fn section(&mut self, p: &crate::model::Profile, name: &str, (width, depth): (f64, f64)) -> u64 {
        use crate::profiles::Shape;
        let c = self.point(P2(0.0, 0.0));
        let x = if p.turned { format!("#{}", self.add("IFCDIRECTION((-1.,0.))")) } else { "$".into() };
        let at = self.add(format!("IFCAXIS2PLACEMENT2D(#{c},{x})"));
        let name = if name.is_empty() { "$".to_string() } else { s(name) };
        let radius = if p.radius > 0.0 { real(p.radius) } else { "$".into() };
        let slope = if p.slope > 0.0 { real(p.slope.atan()) } else { "$".into() };
        let (w, d) = (real(width), real(depth));
        // A curb's section has no parameterized profile in IFC4: its outline.
        if p.shape.curb() {
            let ring = p.rings(width, depth).into_iter().next().unwrap_or_default();
            let o = self.polyline(&ring);
            return self.add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,{name},#{o})"));
        }
        self.add(match p.shape {
            Shape::I => {
                format!("IFCISHAPEPROFILEDEF(.AREA.,{name},#{at},{w},{d},{},{},{radius},$,{slope})", real(p.web), real(p.flange))
            }
            Shape::U => {
                format!("IFCUSHAPEPROFILEDEF(.AREA.,{name},#{at},{d},{w},{},{},{radius},$,{slope})", real(p.web), real(p.flange))
            }
            Shape::L => format!("IFCLSHAPEPROFILEDEF(.AREA.,{name},#{at},{d},{w},{},{radius},$,$)", real(p.thickness)),
            Shape::T => {
                format!("IFCTSHAPEPROFILEDEF(.AREA.,{name},#{at},{d},{w},{},{},{radius},$,$,$,$)", real(p.web), real(p.flange))
            }
            Shape::Rhs if p.radius > 0.0 => {
                let inner = real((p.radius - p.thickness).max(0.0));
                format!("IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,{name},#{at},{w},{d},{},{inner},{radius})", real(p.thickness))
            }
            Shape::Rhs => format!("IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,{name},#{at},{w},{d},{},$,$)", real(p.thickness)),
            Shape::Chs => format!("IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,{name},#{at},{},{})", real(width / 2.0), real(p.thickness)),
            // Written above, as its outline.
            Shape::Splayed | Shape::Battered | Shape::Bullnose => String::new(),
        })
    }

    /// A profile around `outer`, less `holes`.
    fn profile(&mut self, outer: &[P2], holes: &[Vec<P2>]) -> u64 {
        let o = self.polyline(outer);
        if holes.is_empty() {
            return self.add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{o})"));
        }
        let inner: Vec<u64> = holes.iter().map(|h| self.polyline(h)).collect();
        self.add(format!("IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{o},({}))", refs(&inner)))
    }

    /// A body: `profile` swept `depth` along the z axis of placement `at`, which aims it anywhere.
    fn body_along(&mut self, profile: u64, at: u64, depth: f64) -> u64 {
        let solid = self.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{at},#{},{})", self.z, real(depth)));
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','SweptSolid',(#{solid}))", self.body));
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    }

    /// A disk of `radius` swept along each straight piece of `path` (a sweep round a sharp corner is no solid IfcOpenShell
    /// builds), as one body.
    fn disks_along(&mut self, path: &[P3], radius: f64) -> u64 {
        let pts: Vec<u64> =
            path.iter().map(|q| self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(q[0]), real(q[1]), real(q[2])))).collect();
        let radius = real(radius);
        let mut disks = Vec::new();
        for (piece, ends) in pts.windows(2).zip(path.windows(2)) {
            if let ([a, b], [p, q]) = (piece, ends)
                && crate::rebar::length(&[*p, *q]) > crate::model::TOL
            {
                let line = self.add(format!("IFCPOLYLINE((#{a},#{b}))"));
                // IFC2x3 requires where the sweep starts and ends: the whole of its one segment, 0 to 1.
                let ends = if self.schema == Schema::Ifc2x3 { "0.,1." } else { "$,$" };
                disks.push(self.add(format!("IFCSWEPTDISKSOLID(#{line},{radius},$,{ends})")));
            }
        }
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','AdvancedSweptSolid',({}))", self.body, refs(&disks)));
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    }

    /// Axes at the origin with the z axis along `z` and the x axis along `x`, which is square to it.
    fn aim(&mut self, z: P3, x: P3) -> u64 {
        let o = self.add("IFCCARTESIANPOINT((0.,0.,0.))");
        let dir = |w: &mut Step, d: P3| w.add(format!("IFCDIRECTION(({},{},{}))", ratio(d[0]), ratio(d[1]), ratio(d[2])));
        let (z, x) = (dir(self, z), dir(self, x));
        self.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{z},#{x})"))
    }

    /// `Pset_*Common` of something structural: it carries load.
    fn load_bearing(&mut self, ent: u64, pset: &'static str, id: Id) {
        let load = self.add("IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$)");
        self.common.entry(id).or_insert((ent, pset, Vec::new())).2.push(load);
    }

    /// A body: `profile` swept `depth` up from `bottom`, plus any extra representations.
    fn body(&mut self, profile: u64, bottom: f64, depth: f64, extra: &[u64]) -> u64 {
        self.bodies(&[(profile, bottom, depth)], extra, None)
    }

    /// A body of solids, each a profile swept `depth` up from `bottom` and styled in `style` when there's one, plus any
    /// extra representations.
    fn bodies(&mut self, solids: &[(u64, f64, f64)], extra: &[u64], style: Option<u64>) -> u64 {
        let items: Vec<u64> = solids
            .iter()
            .map(|&(profile, bottom, depth)| {
                let at = if bottom == 0.0 { self.world } else { self.axes((0.0, 0.0, bottom), None) };
                let solid = self.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{at},#{},{})", self.z, real(depth)));
                if let Some(style) = style {
                    self.add(format!("IFCSTYLEDITEM(#{solid},(#{style}),$)"));
                }
                solid
            })
            .collect();
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','SweptSolid',({}))", self.body, refs(&items)));
        // Body first: readers that take the first representation get the solid.
        let reps: Vec<u64> = std::iter::once(rep).chain(extra.iter().copied()).collect();
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({}))", refs(&reps)))
    }

    /// A body of closed shells: around each of the flat counter-clockwise `faces` and its copy
    /// `rise` above; heights from `base`.
    fn breps(&mut self, faces: &[Vec<P3>], base: f64, rise: f64) -> u64 {
        let breps: Vec<u64> = faces.iter().map(|face| self.brep(face, base, rise)).collect();
        self.solid(&breps, &[])
    }

    /// A body of closed shells, plus any extra representations.
    fn solid(&mut self, breps: &[u64], extra: &[u64]) -> u64 {
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','Brep',({}))", self.body, refs(breps)));
        let reps: Vec<u64> = std::iter::once(rep).chain(extra.iter().copied()).collect();
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({}))", refs(&reps)))
    }

    /// A closed shell around a ring in plan, counter-clockwise, from one plane up to another;
    /// heights from `base`.
    fn prism(&mut self, ring: &[P2], bottom: &walls::Plane, top: &walls::Plane, base: f64) -> u64 {
        let at = |q: &P2, p: &walls::Plane| [q.0, q.1, p.at(*q) - base];
        let (b, t): (Vec<P3>, Vec<P3>) = ring.iter().map(|q| (at(q, bottom), at(q, top))).unzip();
        self.shell(&b, &t)
    }

    /// What the GlobalIds of truss `id`'s number `n`, of its run, are made from: of the first the truss's own GUID, of another that and
    /// its number, so they stay when the run grows.
    fn truss_key(&self, id: Id, n: u32) -> u64 {
        let own = self.own.get(&id).map_or(id, |g| fold(*g));
        if n <= 1 { own } else { mix(own ^ u64::from(n).wrapping_mul(0x9E37_79B9_7F4A_7C15)) }
    }

    /// A truss's pieces, one of each for each of its plies, in the truss's placement `at` (its start, along its line, at
    /// `base`): each an `IfcMember`, a chord a CHORD, an end post a POST and a web a MEMBER, its outline as it is cut swept
    /// across it. Each has its role for its name, its size for its object type and its key for its tag, and its GlobalId from
    /// the truss's `host` key ([`Self::truss_key`]), its ply and its key, so it stays while the piece does.
    fn truss_pieces(
        &mut self,
        m: &Model,
        host: u64,
        (ty, t, shape): (&crate::truss::TrussType, &crate::truss::Truss, &crate::truss::Shape),
        at: u64,
        base: f64,
    ) -> Vec<u64> {
        use crate::framing::Role;
        let hashed = |t: &str| t.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
        let mut out = Vec::new();
        let mut made: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
        for (ply, middle) in crate::truss::plies(t, crate::truss::ply_width(ty)).enumerate() {
            // A web's key is its GUID, which a tag is no place for: its number in the truss.
            let mut webs = 0;
            for piece in &shape.pieces {
                let tag = if piece.key.starts_with("web/") {
                    webs += 1;
                    format!("web {webs}")
                } else {
                    piece.key.clone()
                };
                let x = ty.section(piece.role);
                // Its outline, along the truss and up, swept across it: the profile's x is along, its y up, so it goes to the right.
                let ring: Vec<P2> = piece.ring.iter().map(|q| P2(q.0, q.1 - base)).collect();
                let profile = self.profile(&ring, &[]);
                let from = self.aim([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
                let body = self.body_along(profile, from, x.width);
                let kind = match piece.role {
                    Role::TopChord | Role::BottomChord => "CHORD",
                    Role::EndPost => "POST",
                    _ => "MEMBER",
                };
                let place = self.place(Some(at), (0.0, middle + x.width / 2.0, 0.0), None);
                let key = format!("{ply}/{}", piece.key);
                // Named by its size, as every product by its type: a name of its own would be read back as its mark.
                let size = s(&x.called());
                let ent = self.add(format!(
                    "IFCMEMBER({},$,{size},{},{size},#{place},#{body},{},.{kind}.)",
                    self.guid(TRUSS_PIECE, mix(host ^ hashed(&key))),
                    s(piece.role.name()),
                    s(&tag),
                ));
                made.entry(x.material.as_str()).or_default().push(ent);
                out.push(ent);
            }
        }
        for (material, ents) in made {
            if material.is_empty() {
                continue;
            }
            let of = self.material(m, material);
            let key = mix(host ^ hashed(material));
            self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{of})", self.guid(TRUSS_MATERIALS, key), refs(&ents)));
        }
        out
    }

    /// Framing `f`'s members, wall, floor or roof `id`'s, each placed in the placement `at` of the framing's frame (its origin,
    /// its `s` axis, at `base`), or a member's own frame in that: a box swept up, or a bevelled or sloped one's closed shell. A
    /// wall's are each an `IfcMember`, a stud, a king, a jack or a cripple a STUD, a plate or a sill a PLATE, a header or
    /// blocking a MEMBER; a floor's joists, rims, trimmers and headers each an `IfcBeam`, a JOIST, and its blocking an
    /// `IfcMember`, a MEMBER; a roof's rafters and trimmers each an `IfcMember`, a RAFTER, and its ridge boards, rims, headers
    /// and blocking `IfcMember`s, MEMBERs (IFC4 has no kind of member for them). Each
    /// has its role for its name and object type and its key for its tag; its GlobalId comes from the host's GUID and its key,
    /// so it stays while the member does. All in the framing's material.
    fn members(&mut self, m: &Model, id: Id, f: &crate::framing::Framing, at: u64, base: f64) -> Vec<u64> {
        use crate::framing::Role;
        let host = self.own.get(&id).map_or(id, |g| fold(*g));
        let floor = matches!(m.elements.get(id), Some(Element::Floor(_)));
        let roof = matches!(m.elements.get(id), Some(Element::Roof(_)));
        let mut out = Vec::new();
        for member in &f.members {
            let ([s0, s1], [a0, a1], [b0, b1], [t0, t1]) = (member.s, member.across, member.bottom, member.top);
            let shape = if b0 == b1 && t0 == t1 {
                let profile = self.rectangle(P2((s0 + s1) / 2.0, (a0 + a1) / 2.0), P2(s1 - s0, a1 - a0));
                self.body(profile, b0 - base, t0 - b0, &[])
            } else {
                let plane = |z0: f64, z1: f64| {
                    let k = (z1 - z0) / (s1 - s0).max(1e-9);
                    walls::Plane { z: z0 - k * s0, g: P2(k, 0.0) }
                };
                let ring = [P2(s0, a0), P2(s1, a0), P2(s1, a1), P2(s0, a1)];
                let brep = self.prism(&ring, &plane(b0, b1), &plane(t0, t1), base);
                self.solid(&[brep], &[])
            };
            let (class, kind) = match member.role {
                Role::Joist | Role::Rim | Role::Trimmer | Role::Header if floor => ("IFCBEAM", "JOIST"),
                Role::Rafter | Role::Trimmer if roof => ("IFCMEMBER", "RAFTER"),
                Role::Rafter => ("IFCMEMBER", "RAFTER"),
                Role::Stud | Role::King | Role::Jack | Role::Cripple => ("IFCMEMBER", "STUD"),
                Role::BottomPlate | Role::TopPlate | Role::Sill => ("IFCMEMBER", "PLATE"),
                Role::Header
                | Role::Blocking
                | Role::Joist
                | Role::Rim
                | Role::Trimmer
                | Role::Ridge
                | Role::TopChord
                | Role::BottomChord
                | Role::Web
                | Role::EndPost => ("IFCMEMBER", "MEMBER"),
            };
            // A wall's in its wall's placement, which is the framing's frame. A floor's or a roof's in its own placement,
            // which is in plan: the member's own frame, or the framing's, placed there directly, since IFC2x3 lets a
            // placement place one product and no more, so no placement of the framing's frame alone.
            let place = match (member.frame, floor || roof) {
                (Some([o, x]), true) => self.place(Some(at), (o.0, o.1, 0.0), Some(x)),
                (None, true) => self.place(Some(at), (f.origin.0, f.origin.1, 0.0), Some(f.x_axis)),
                (Some([o, x]), false) => {
                    let (d, y) = (o - f.origin, f.x_axis.perp());
                    self.place(Some(at), (d.dot(f.x_axis), d.dot(y), 0.0), Some(P2(x.dot(f.x_axis), x.dot(y))))
                }
                (None, false) => self.place(Some(at), (0.0, 0.0, 0.0), None),
            };
            let key = member.key.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
            let role = s(member.role.name());
            out.push(self.add(format!(
                "{class}({},$,{role},$,{role},#{place},#{shape},{},.{kind}.)",
                self.guid(FRAMING_MEMBER, mix(host ^ key)),
                s(&member.key)
            )));
        }
        if !out.is_empty() && !f.material.is_empty() {
            let material = self.material(m, &f.material);
            self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{material})", self.guid(FRAMING_MATERIALS, id), refs(&out)));
        }
        out
    }

    /// Landings: each a slab from `below` under `base` up to its top, placed in `at`, whose heights are from `base`; and the
    /// treads that are no run's (a curved flight's, winders, a spiral's, one level with a floor), each a flight of one tread, of
    /// the kind `treads` says.
    fn landings(&mut self, l: &stairs::Layout, at: u64, (base, below): (f64, f64), id: Id, treads: &str) -> Vec<u64> {
        l.pads
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let pat = self.place(Some(at), (0.0, 0.0, 0.0), None);
                let profile = self.profile(&p.ring, &[]);
                let shape = self.body(profile, -below, p.z - base + below, &[]);
                if p.tread {
                    let guid = self.guid(FLIGHT, self.part(id, 10_000 + i));
                    return self.add(format!("IFCSTAIRFLIGHT({guid},$,'Tread',$,$,#{pat},#{shape},$,1,1,$,$,.{treads}.)"));
                }
                self.add(format!("IFCSLAB({},$,'Landing',$,$,#{pat},#{shape},$,.LANDING.)", self.guid(LANDING, self.part(id, i))))
            })
            .collect()
    }

    /// A solid of a stair, its heights from `base`: a face set with `meshed`, else a closed shell.
    fn stair_body(&mut self, shape: &stairs::Shape, meshed: bool, base: f64) -> u64 {
        match shape {
            stairs::Shape::Prism(ring, low, high) if !meshed => self.prism(ring, low, high, base),
            shape => {
                let tris: Vec<[P3; 3]> = shape.tris().iter().map(|t| t.map(|p| [p[0], p[1], p[2] - base])).collect();
                self.faceset(&tris)
            }
        }
    }

    /// A railing, placed in `at`: made of its parts, each a product of its own as IFC has it (a rail an `IfcRailing` of kind
    /// HANDRAIL, a post an `IfcMember` POST, a baluster an `IfcMember` BALUSTER, a panel an `IfcPlate` INFILLPANEL), its
    /// shape closed shells and its material its own; the railing itself its rail's top line as its axis (in the `axis`
    /// context); heights from `base`.
    fn railing(&mut self, m: &Model, id: Id, rl: &Railing, at: u64, base: f64, axis: u64) -> u64 {
        let height = m.types.railing.get(&rl.type_name).map_or(0.0, |t| crate::railings::built_height(m, t));
        let along = stairs::railing_along(m, rl);
        let pts: Vec<u64> = along
            .iter()
            .map(|(p, z)| self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(p.0), real(p.1), real(z + height - base))))
            .collect();
        let line = self.add(format!("IFCPOLYLINE(({}))", refs(&pts)));
        let axis_rep = self.add(format!("IFCSHAPEREPRESENTATION(#{axis},'Axis','Curve3D',(#{line}))"));
        let shape = self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{axis_rep}))"));
        let rat = self.place(Some(at), (0.0, 0.0, 0.0), None);
        let name = s(&rl.type_name);
        let whole = self.add(format!("IFCRAILING({},$,{name},$,{name},#{rat},#{shape},'{id}',.GUARDRAIL.)", self.guid(ELEMENT, id)));
        // What it measures: its length along the line it is written with as its axis, up a stair's slope.
        let length: f64 = along.windows(2).map(|w| w[0].0.dist(w[1].0).hypot(w[1].1 - w[0].1)).sum();
        self.quantities(whole, "Qto_RailingBaseQuantities", &[("Length", "LENGTH", length)], id);
        // Its parts, the pieces of one part (a panel's along a bend) one product.
        let mut parts: Vec<(crate::model::PartAt, String, Vec<u64>, bool)> = Vec::new();
        let guards: Vec<&str> = m
            .types
            .railing
            .get(&rl.type_name)
            .map_or(&[][..], |t| &t.rails[..])
            .iter()
            .filter(|r| r.role == crate::model::RailRole::Guard)
            .map(|r| r.name.as_str())
            .collect();
        let all = crate::railings::parts(m, rl);
        // The rails with a cap over a post or on brackets: as face sets, all of it one kind of shape in a product.
        let capped: Vec<&crate::model::PartAt> = all
            .iter()
            .filter(|p| {
                p.at.kind == crate::model::RailingPartKind::Rail && (p.bracket || matches!(p.piece, crate::railings::Piece::Upright(_)))
            })
            .map(|p| &p.at)
            .collect();
        for part in &all {
            // A family's upright in its own shape, as a face set.
            let mut set = |tris: Vec<[P3; 3]>| {
                let tris: Vec<[P3; 3]> = tris.iter().map(|t| t.map(|p| [p[0], p[1], p[2] - base])).collect();
                (vec![self.faceset(&tris)], true)
            };
            let (breps, meshed) = match &part.piece {
                crate::railings::Piece::Upright(u) => set(u.mesh().0),
                crate::railings::Piece::Sweep { path, profile, .. } if capped.contains(&&part.at) => {
                    set(crate::railings::sweep(path, profile).0)
                }
                piece => (piece.prisms().iter().map(|(ring, bottom, top)| self.prism(ring, bottom, top, base)).collect(), false),
            };
            match parts.iter_mut().find(|(a, ..)| *a == part.at) {
                Some((_, _, all, _)) => all.extend(breps),
                None => parts.push((part.at.clone(), part.material.clone(), breps, meshed)),
            }
        }
        let mut made = Vec::new();
        let mut by_material: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for (k, (part, material, breps, meshed)) in parts.into_iter().enumerate() {
            let shape = if meshed { self.tessellated(&breps) } else { self.solid(&breps, &[]) };
            let place = self.place(Some(rat), (0.0, 0.0, 0.0), None);
            let (class, kind, user) = match crate::railings::ifc_class(part.kind) {
                (class, _, user) if part.kind == crate::model::RailingPartKind::Rail && guards.contains(&part.name.as_str()) => {
                    (class, "GUARDRAIL", user)
                }
                own => own,
            };
            let label = s(&crate::railings::named(&part));
            let object = user.map_or_else(|| "$".to_string(), s);
            let tag = s(&format!("{id}/{k}"));
            let ent = self.add(format!(
                "{class}({},$,{label},$,{object},#{place},#{shape},{tag},.{kind}.)",
                self.guid(RAILING_PART, mix(id ^ ((k as u64 + 1) << 40)))
            ));
            if !material.is_empty() {
                by_material.entry(material).or_default().push(ent);
            }
            made.push(ent);
        }
        for (k, (material, ents)) in by_material.into_iter().enumerate() {
            let mat = self.material(m, &material);
            self.add(format!(
                "IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{mat})",
                self.guid(RAILING_PART_MATERIALS, mix(id ^ ((k as u64 + 1) << 40))),
                refs(&ents)
            ));
        }
        if !made.is_empty() {
            self.add(format!("IFCRELAGGREGATES({},$,$,$,#{whole},({}))", self.guid(RAILING_PARTS, id), refs(&made)));
        }
        whole
    }

    /// A closed shell around the flat counter-clockwise `face` and its copy `rise` above, its
    /// faces turned out; heights from `base`.
    fn brep(&mut self, face: &[[f64; 3]], base: f64, rise: f64) -> u64 {
        let ring = |up: f64| -> Vec<[f64; 3]> { face.iter().map(|p| [p[0], p[1], p[2] - base + up]).collect() };
        self.shell(&ring(0.0), &ring(rise))
    }

    /// A closed solid's shell (`model::Polyhedron`): each corner written once, so its faces share their edges; heights
    /// from `base`.
    fn polyhedron(&mut self, (corners, faces): &crate::model::Polyhedron, base: f64) -> u64 {
        let pts: Vec<u64> =
            corners.iter().map(|p| self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(p[0]), real(p[1]), real(p[2] - base)))).collect();
        let faces: Vec<u64> = faces
            .iter()
            .map(|loops| {
                let bounds: Vec<u64> = loops
                    .iter()
                    .enumerate()
                    .map(|(k, l)| {
                        let refs_: Vec<u64> = l.iter().filter_map(|&i| pts.get(i).copied()).collect();
                        let lp = self.add(format!("IFCPOLYLOOP(({}))", refs(&refs_)));
                        let kind = if k == 0 { "IFCFACEOUTERBOUND" } else { "IFCFACEBOUND" };
                        self.add(format!("{kind}(#{lp},.T.)"))
                    })
                    .collect();
                self.add(format!("IFCFACE(({}))", refs(&bounds)))
            })
            .collect();
        let shell = self.add(format!("IFCCLOSEDSHELL(({}))", refs(&faces)));
        self.add(format!("IFCFACETEDBREP(#{shell})"))
    }

    /// A closed shell from the counter-clockwise `bottom` ring up to `top`, the same points above
    /// it: its faces turned out.
    fn shell(&mut self, bottom: &[[f64; 3]], top: &[[f64; 3]]) -> u64 {
        let mut ring = |pts: &[[f64; 3]]| -> Vec<u64> {
            pts.iter().map(|p| self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(p[0]), real(p[1]), real(p[2])))).collect()
        };
        let (bottom, top) = (ring(bottom), ring(top));
        let mut loops = vec![bottom.iter().rev().copied().collect(), top.clone()];
        let pairs = || bottom.iter().zip(&top);
        loops.extend(pairs().zip(pairs().cycle().skip(1)).map(|((b0, t0), (b1, t1))| vec![*b0, *b1, *t1, *t0]));
        let faces: Vec<u64> = loops
            .iter()
            .map(|l| {
                let lp = self.add(format!("IFCPOLYLOOP(({}))", refs(l)));
                let bound = self.add(format!("IFCFACEOUTERBOUND(#{lp},.T.)"));
                self.add(format!("IFCFACE((#{bound}))"))
            })
            .collect();
        let shell = self.add(format!("IFCCLOSEDSHELL(({}))", refs(&faces)));
        self.add(format!("IFCFACETEDBREP(#{shell})"))
    }
}

/// Roof `id`'s fascias as the writer takes them (`coverings`): a covering of the user's kind FASCIA each (IFC has no value
/// for one), named by its fascia type, its Tag its Mark where it has one, its placement in its own set.
fn roof_fascias<'m>(m: &'m Model, id: Id, r: &'m crate::model::Roof) -> Vec<coverings::Swept<'m>> {
    use coverings::Value::{Bool, Label, Length};
    crate::fascia::built_each(m, id)
        .into_iter()
        .filter_map(|(i, pieces)| {
            let f = r.fascias.get(i)?;
            let kind = m.types.fascia.get(&f.type_name)?;
            let at = match f.at {
                crate::fascia::FasciaAt::Bottom => "bottom",
                crate::fascia::FasciaAt::Top => "top",
            };
            let edges: Vec<String> = f.edges.iter().map(ToString::to_string).collect();
            let mut values = vec![
                ("Edges", Label(edges.join(" "))),
                ("At", Label(at.into())),
                ("Horizontal", Length(f.horizontal)),
                ("Vertical", Length(f.vertical)),
                ("Flip", Bool(f.flip)),
                ("UpsideDown", Bool(f.upside_down)),
                ("Angle", coverings::Value::Angle(f.angle)),
            ];
            // What it does along a gable, where it runs along one: its end cut up the slope, or its level return's length.
            if crate::fascia::rake::climbs(m, r, f) {
                let cut = crate::fascia::RakeCut::ALL.iter().find(|(c, _)| *c == f.rake_cut).map_or("", |(_, name)| *name);
                values.push(("RakeCut", Label(cut.into())));
                if f.rake_cut == crate::fascia::RakeCut::Horizontal {
                    values.push(("RakeCutOffset", Length(f.rake_cut_offset)));
                }
            } else if f.gable == crate::fascia::GableRun::Return {
                values.push(("Gable", Label("return".into())));
                if let Some(long) = f.return_length {
                    values.push(("ReturnLength", Length(long)));
                }
            }
            Some(coverings::Swept {
                guid: f.guid,
                pieces,
                label: f.type_name.clone(),
                profile: &kind.profile,
                type_name: &kind.profile_type,
                kind: coverings::Kind::User("FASCIA"),
                set: "BIMCraft_Fascia",
                values,
                tag: if f.mark.is_empty() { f.id.to_string() } else { f.mark.clone() },
                length: Some(crate::fascia::length(m, id, i)),
            })
        })
        .collect()
}

/// Wall `id`'s sweeps as the writer takes them (`coverings`): a MOLDING each, its placement in its own set.
fn wall_sweeps<'m>(m: &'m Model, id: Id, wl: &'m crate::model::Wall) -> Vec<coverings::Swept<'m>> {
    use coverings::Value::{Bool, Label, Length};
    walls::sweeps::built_each(m, id, None)
        .into_iter()
        .filter_map(|(i, pieces)| {
            let sw = wl.sweeps.get(i)?;
            let face = match sw.face {
                walls::sweeps::SweepFace::Exterior => "exterior",
                walls::sweeps::SweepFace::Interior => "interior",
            };
            let mut values = vec![("Face", Label(face.into()))];
            if sw.vertical {
                values.push(("Along", Length(sw.along)));
            } else {
                values.push(("Height", Length(sw.height)));
            }
            values.extend([
                ("Offset", Length(sw.offset)),
                ("Flip", Bool(sw.flip)),
                ("Vertical", Bool(sw.vertical)),
                ("StartOffset", Length(sw.start_offset)),
                ("EndOffset", Length(sw.end_offset)),
            ]);
            Some(coverings::Swept {
                guid: sw.guid,
                pieces,
                label: format!("{} : {}", sw.profile, sw.type_name),
                profile: &sw.profile,
                type_name: &sw.type_name,
                kind: coverings::Kind::Predefined("MOLDING"),
                set: "BIMCraft_WallSweep",
                values,
                tag: sw.id.to_string(),
                length: None,
            })
        })
        .collect()
}

/// The `Pset_*Common` an element's IFC entity carries; none for what has none BIMCraft writes.
fn common_pset(m: &Model, e: &Element) -> Option<&'static str> {
    Some(match e {
        Element::Wall(_) => "Pset_WallCommon",
        Element::Floor(_) => "Pset_SlabCommon",
        Element::Roof(_) => "Pset_RoofCommon",
        Element::Ceiling(_) | Element::Soffit(_) => "Pset_CoveringCommon",
        Element::Door(_) => "Pset_DoorCommon",
        Element::Window(_) => "Pset_WindowCommon",
        Element::Column(_) | Element::StructuralColumn(_) => "Pset_ColumnCommon",
        Element::Component(c) if m.is_column(c) => "Pset_ColumnCommon",
        Element::Beam(_) => "Pset_BeamCommon",
        Element::Footing(_) | Element::StripFooting(_) => "Pset_FootingCommon",
        Element::Stair(_) => "Pset_StairCommon",
        Element::Ramp(_) => "Pset_RampCommon",
        Element::Railing(_) => "Pset_RailingCommon",
        _ => return None,
    })
}

/// What the work does to an element, in IFC's words for `Pset_*Common.Status`.
fn ifc_status(m: &Model, e: &Element) -> Option<&'static str> {
    e.params()?;
    let at = |key| phasing::value(m, e, key).and_then(|n| phasing::index(m, n));
    let created = at(phasing::CREATED).unwrap_or(0);
    Some(match at(phasing::DEMOLISHED) {
        Some(d) if d == created => "TEMPORARY",
        Some(_) => "DEMOLISH",
        None if created == 0 => "EXISTING",
        None => "NEW",
    })
}

/// The length round a closed ring, mm.
fn perimeter(ring: &[P2]) -> f64 {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.dist(*b)).sum()
}

/// What a beam or a column measures, for its `Qto_BeamBaseQuantities` or `Qto_ColumnBaseQuantities`: its length (a column's
/// height), the area of its section (m²), its outer surface (m²) and its volume (m³). The outer surface is the sides only,
/// perimeter by length, without the two ends, as IFC 4.3 defines it for these sets. IFC gives the gross surface (with the
/// ends) only when the outer surface and the section can't be given apart, so it isn't written: a reader adds two sections.
/// The gross volume is the section by the length. `net` is what `quantities::take` makes of it, which has the member counted between the
/// faces of its columns and the floor over its sides taken off a beam; it is written where there is one (a steel section has none).
fn member_quantities(
    width: f64,
    depth: f64,
    round: bool,
    length: f64,
    profile: Option<&crate::model::Profile>,
    net: Option<f64>,
) -> Vec<(&'static str, &'static str, f64)> {
    let (area, perimeter) = if let Some(p) = profile {
        (p.area(width, depth), p.perimeter(width, depth))
    } else if round {
        (std::f64::consts::PI * width * width / 4.0, std::f64::consts::PI * width)
    } else {
        (width * depth, 2.0 * (width + depth))
    };
    let mut values = vec![
        ("Length", "LENGTH", length),
        ("CrossSectionArea", "AREA", area / 1e6),
        ("OuterSurfaceArea", "AREA", perimeter * length / 1e6),
        ("GrossVolume", "VOLUME", area * length / 1e9),
    ];
    values.extend(net.map(|v| ("NetVolume", "VOLUME", v)));
    values
}

/// The base quantities of a pipe, a duct, a conduit, a tray, a wire or a cable, by the segment class it is written as: the
/// class, its set's name, the name the area of its section has there, and whether the set has its outer surface. A pipe's, a
/// duct's, a conduit's and a tray's section is the one they are drawn with, the whole of it: the model has no wall
/// thickness, so no net section. A wire's and a cable's section as drawn is not its conductors', so only its length is
/// given. A class that is not here has no such set (a curb's member).
const SEGMENT_QUANTITIES: &[(&str, &str, Option<&str>, bool)] = &[
    ("IFCPIPESEGMENT", "Qto_PipeSegmentBaseQuantities", Some("GrossCrossSectionArea"), true),
    ("IFCDUCTSEGMENT", "Qto_DuctSegmentBaseQuantities", Some("GrossCrossSectionArea"), true),
    ("IFCCABLECARRIERSEGMENT", "Qto_CableCarrierSegmentBaseQuantities", Some("CrossSectionArea"), false),
    ("IFCCABLESEGMENT", "Qto_CableSegmentBaseQuantities", None, false),
];

/// What a segment measures, for its set of [`SEGMENT_QUANTITIES`]: its `length` along its centre line as it is drawn, between
/// the connectors of its fittings, as IFC defines it for these sets; the area of its section (m²) as `section`, where the set
/// names one; and, where `surface`, its outer surface (m²), the sides only, perimeter by length, as IFC defines it.
fn segment_quantities(
    section: Option<&'static str>,
    surface: bool,
    (width, depth, round): (f64, f64, bool),
    length: f64,
) -> Vec<(&'static str, &'static str, f64)> {
    let (area, perimeter) = if round {
        (std::f64::consts::PI * width * width / 4.0, std::f64::consts::PI * width)
    } else {
        (width * depth, 2.0 * (width + depth))
    };
    let mut values = vec![("Length", "LENGTH", length)];
    values.extend(section.map(|name| (name, "AREA", area / 1e6)));
    if surface {
        values.push(("OuterSurfaceArea", "AREA", perimeter * length / 1e6));
    }
    values
}

/// What a wall measures, for its `Qto_WallBaseQuantities`: its length along its axis, its thickness and height, its side
/// (length by height, m²) and that less its doors, windows and the voids their families cut (`Model::quantities`), and
/// both through its thickness (m³), its joins aside. An attached wall has no single height; its volumes follow its
/// clipped prisms, its side areas those volumes over its thickness.
fn wall_quantities(m: &Model, id: Id, wl: &crate::model::Wall) -> Vec<(&'static str, &'static str, f64)> {
    let (length, width) = (Axis::of(wl).length(), m.thickness(wl));
    let mut values = vec![("Length", "LENGTH", length), ("Width", "LENGTH", width)];
    if wl.attach_top.is_none() && wl.attach_base.is_none() {
        values.push(("Height", "LENGTH", m.top_z(wl) - m.base_z(wl)));
    }
    let volume = |openings| crate::view3d::wall_volume(m, id, openings);
    let (gross, net) = (volume(false), volume(true));
    // Of a type the project doesn't have, it is 0 thick: no side is known from its volume.
    if width > 0.0 {
        values.extend([("GrossSideArea", "AREA", gross / width / 1e6), ("NetSideArea", "AREA", net / width / 1e6)]);
    }
    // By material priority, less what it loses and with what its layers gain by running on: the gross is never less.
    let net = m.volume(id).unwrap_or(net);
    values.extend([("GrossVolume", "VOLUME", gross.max(net) / 1e9), ("NetVolume", "VOLUME", net / 1e9)]);
    values
}

/// Grids span storeys, so their placement and containment belong to the building. Each real axis is written once.
fn grids(w: &mut Step, m: &Model, building: u64, building_at: u64, context: u64) {
    let grids: Vec<_> = m.elements.iter().filter_map(|(id, e)| if let Element::Grid(g) = e { Some((*id, g)) } else { None }).collect();
    let Some((first_id, first)) = grids.first() else { return };
    let along = (first.end - first.start).unit();
    let (mut u, mut v, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    for (_, g) in &grids {
        let (a, b) = (w.point(g.start), w.point(g.end));
        let line = w.add(format!("IFCPOLYLINE((#{a},#{b}))"));
        lines.push(line);
        if grids.len() > 1 {
            let axis = w.add(format!("IFCGRIDAXIS({},#{line},.T.)", s(&g.name)));
            if along.cross((g.end - g.start).unit()).abs() < 1e-9 {
                u.push(axis);
            } else {
                v.push(axis);
            }
        }
    }
    let at = w.place(Some(building_at), (0.0, 0.0, 0.0), None);
    let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{context},'Axis','Curve2D',({}))", refs(&lines)));
    let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
    let ent = if grids.len() == 1 {
        // IFC4.3 added `PredefinedType`.
        let kind = if w.schema == Schema::Ifc4x3 { ",$" } else { "" };
        w.add(format!("IFCANNOTATION({},$,{},$,'{GRID_AXIS}',#{at},#{shape}{kind})", w.guid(ELEMENT, *first_id), s(&first.name)))
    } else {
        // IFC requires U and V to be nonempty. For parallel axes, put the last real axis in V; IRREGULAR promises no
        // rectangular layout. A lone axis instead uses the annotation above: sharing it across U/V violates WR2.
        if v.is_empty()
            && let Some(last) = u.pop()
        {
            v.push(last);
        }
        w.add(format!("IFCGRID({},$,'Grid',$,$,#{at},#{shape},({}),({}),$,.IRREGULAR.)", w.guid(GRID, 0), refs(&u), refs(&v)))
    };
    w.add(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE({},$,$,$,(#{ent}),#{building})", w.guid(GRID_CONTAINS, 0)));
}

/// Where an IFC file's coordinates have their origin: the internal origin (geometry as the model holds it), the Project Base
/// Point, the Survey Point, or the shared coordinates themselves (map coordinates in the file, turned to true north).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    #[default]
    Internal,
    Base,
    Survey,
    Shared,
}

impl Origin {
    pub const NAMES: &str = "internal, base, survey or shared";

    pub fn parse(s: &str) -> Option<Origin> {
        Some(match s {
            "internal" => Origin::Internal,
            "base" => Origin::Base,
            "survey" => Origin::Survey,
            "shared" => Origin::Shared,
            _ => return None,
        })
    }
}

/// The model as IFC4, its coordinates the internal ones.
pub fn export(m: &Model) -> String {
    export_with(m, true, Origin::Internal, Schema::Ifc4)
}

/// A plane angle as IFC's compound measure: degrees, minutes, seconds and millionths of a second, all of its sign.
fn compound(deg: f64) -> String {
    let micro = (deg.abs() * 3_600_000_000.0).round() as i64;
    let sign = if deg < 0.0 { -1 } else { 1 };
    let (d, rest) = (micro / 3_600_000_000, micro % 3_600_000_000);
    let (min, rest) = (rest / 60_000_000, rest % 60_000_000);
    let (sec, millionths) = (rest / 1_000_000, rest % 1_000_000);
    format!("({},{},{},{})", sign * d, sign * min, sign * sec, sign * millionths)
}

/// The model as IFC4, its coordinates' origin at `at`, with the active site's true north and, where it names a coordinate
/// reference system, its map conversion from that origin (`IfcMapConversion`, `IfcProjectedCRS`).
pub fn export_at(m: &Model, at: Origin) -> String {
    export_as(m, at, Schema::Ifc4)
}

/// [`export_at`], in `schema`.
pub fn export_as(m: &Model, at: Origin, schema: Schema) -> String {
    export_with(m, true, at, schema)
}

/// [`export_as`], with or without the components referenced in the rooms they stand in.
pub(crate) fn export_with(m: &Model, reference_rooms: bool, at: Origin, schema: Schema) -> String {
    let rooms = crate::rooms::Rooms::new(m);
    let own = m.elements.with_guids().map(|(id, g, _)| (id, g)).collect();
    let mut w = Step {
        out: String::new(),
        next: 0,
        uid: m.uid,
        own,
        world: 0,
        z: 0,
        context: 0,
        body: 0,
        materials: BTreeMap::new(),
        common: BTreeMap::new(),
        sets: BTreeMap::new(),
        typed: BTreeMap::new(),
        sections: BTreeMap::new(),
        classified: BTreeMap::new(),
        systems: BTreeMap::new(),
        schema,
        owner: 0,
        mapped: Vec::new(),
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // IFC2x3 requires an owner history of every rooted entity: one for the file, by the project's author with BIMCraft.
    if schema == Schema::Ifc2x3 {
        let info = m.project_info().map(|(_, i)| i);
        let author = info.map(|i| i.author.trim()).filter(|a| !a.is_empty()).unwrap_or("Unknown");
        let organization = info.map(|i| i.organization.trim()).filter(|o| !o.is_empty()).unwrap_or("Unknown");
        let person = w.add(format!("IFCPERSON($,{},$,$,$,$,$,$)", s(author)));
        let organization = w.add(format!("IFCORGANIZATION($,{},$,$,$)", s(organization)));
        let by = w.add(format!("IFCPERSONANDORGANIZATION(#{person},#{organization},$)"));
        let maker = w.add("IFCORGANIZATION($,'BIMCraft',$,$,$)");
        let app = w.add(format!("IFCAPPLICATION(#{maker},'{}','BIMCraft','BIMCraft')", env!("CARGO_PKG_VERSION")));
        w.owner = w.add(format!("IFCOWNERHISTORY(#{by},#{app},$,.NOCHANGE.,$,$,$,{now})"));
    }
    let origin = w.add("IFCCARTESIANPOINT((0.,0.,0.))");
    w.z = w.add("IFCDIRECTION((0.,0.,1.))");
    w.world = w.add(format!("IFCAXIS2PLACEMENT3D(#{origin},$,$)"));
    let co = &m.coordinates;
    // The active site: one map conversion, from the file's origin.
    let g = m.site();
    let map = g.map();
    let (turn_c, turn_s) = (g.rotation.to_radians().cos(), g.rotation.to_radians().sin());
    // The file's origin, as an internal point (none: the shared coordinates' own).
    let from = match at {
        Origin::Internal => Some([0.0; 3]),
        Origin::Base => Some(co.base),
        Origin::Survey => Some(co.survey),
        Origin::Shared => None,
    };
    // True north in the file's axes, where the project has a site: turned from project north in the model's, straight up in
    // the map's.
    let north = match (&m.georeference, from) {
        (None, _) => "$".to_string(),
        (Some(_), Some(_)) => format!("#{}", w.add(format!("IFCDIRECTION(({},{}))", ratio(turn_s), ratio(turn_c)))),
        (Some(_), None) => format!("#{}", w.add("IFCDIRECTION((0.,1.))")),
    };
    let ctx = w.add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{},{north})", w.world));
    w.context = ctx;
    w.body = w.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{ctx},$,.MODEL_VIEW.,$)"));
    let axis = w.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Axis','Model',*,*,*,*,#{ctx},$,.GRAPH_VIEW.,$)"));
    // Where it lies on a map, where a coordinate reference system is named: a projected CRS in metres, and the model context's
    // map conversion to it from the file's origin. IFC4's scale takes the file's unit (mm) to the map's, so it carries the
    // unit with the ground-to-grid scale: 0.9996 in metres is 0.0009996. At the shared origin the file's coordinates are the
    // map's, so the conversion only changes the unit.
    if !g.crs.is_empty() {
        // In its map system's unit, where it names one this version knows: a foot is a unit converted from the metre.
        let to_meter = map.as_ref().map_or(1.0, |i| i.to_meter);
        let metre = w.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
        let unit = if (to_meter - 1.0).abs() < 1e-12 {
            metre
        } else {
            let dims = w.add("IFCDIMENSIONALEXPONENTS(1,0,0,0,0,0,0)");
            let measure = w.add(format!("IFCMEASUREWITHUNIT(IFCLENGTHMEASURE({}),#{metre})", ratio(to_meter)));
            let name = if map.as_ref().is_some_and(|i| i.unit == "US survey foot") { "US SURVEY FOOT" } else { "FOOT" };
            w.add(format!("IFCCONVERSIONBASEDUNIT(#{dims},.LENGTHUNIT.,'{name}',#{measure})"))
        };
        let or_none = |t: &Option<String>| t.as_deref().map_or_else(|| "$".to_string(), s);
        let crs = [
            s(&g.crs),
            or_none(&g.description),
            or_none(&g.geodetic_datum),
            or_none(&g.vertical_datum),
            or_none(&g.map_projection),
            or_none(&g.map_zone),
        ];
        let mm = to_meter * 1000.0;
        let (q, axis, grid) = match from {
            Some(o) => (g.to_shared(o), (turn_c, turn_s), g.scale),
            None => ([0.0; 3], (1.0, 0.0), 1.0),
        };
        let at = [real(q[0] / mm), real(q[1] / mm), real(q[2] / mm), ratio(axis.0), ratio(axis.1)];
        w.map_conversion(ctx, None, crs, unit, at, (1.0 / mm, grid));
    }
    let units = [
        "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)",
        "IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)",
        "IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)",
        "IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)",
        // What a weight quantity is in: a framing member's, a reinforcing bar's.
        "IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.)",
    ]
    .map(|u| w.add(u));
    let units: Vec<u64> = units.into_iter().chain(w.hvac_units(m)).collect();
    let units = w.add(format!("IFCUNITASSIGNMENT(({}))", refs(&units)));
    // The project's information: its status is the project's phase, and its building's name and address the building's.
    let info = m.project_info();
    let said = |t: &str| if t.is_empty() { "$".to_string() } else { s(t) };
    let phase = said(info.map_or("", |(_, i)| i.status.as_str()));
    let project =
        w.add(format!("IFCPROJECT({},$,{},$,$,$,{phase},(#{ctx}),#{units})", w.spatial(PROJECT, m.spatial_guids.project), s(&m.name)));
    w.map_sets(project);
    let site_at = match from {
        Some(o) => w.place(None, (-o[0], -o[1], -o[2]), None),
        None => {
            let q = g.to_shared([0.0; 3]);
            w.place(None, (q[0], q[1], q[2]), Some(P2(turn_c, turn_s)))
        }
    };
    // Plot boundaries are curves, not solids. Their coordinates are site-local XY; their plan level is metadata.
    let plots: Vec<(Id, &crate::model::PropertyLine)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::PropertyLine(pl) => Some((*id, pl)),
            _ => None,
        })
        .collect();
    let footprint = if plots.is_empty() {
        "$".to_string()
    } else {
        let plan = w.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('FootPrint','Model',*,*,*,*,#{ctx},$,.PLAN_VIEW.,$)"));
        let curves: Vec<u64> = plots
            .iter()
            .map(|(_, pl)| {
                let points: Vec<u64> = pl.points.iter().chain(pl.points.first()).map(|p| w.point(*p)).collect();
                w.add(format!("IFCPOLYLINE(({}))", refs(&points)))
            })
            .collect();
        let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{plan},'FootPrint','Curve2D',({}))", refs(&curves)));
        format!("#{}", w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))")))
    };
    // The site's latitude, longitude and elevation, where its map system is known: of the file's origin, or of the internal one
    // in map coordinates.
    let frames = m.frames();
    let geo = map
        .as_ref()
        .and_then(|_| frames.convert(from.unwrap_or([0.0; 3]), crate::coordinates::Frame::Internal, crate::coordinates::Frame::Wgs84).ok());
    let (lat, lon, elevation) = match (geo, from) {
        (Some(w), Some(o)) => (compound(w[1]), compound(w[0]), real(g.to_shared(o)[2])),
        (Some(w), None) => (compound(w[1]), compound(w[0]), real(0.0)),
        (None, _) => ("$".into(), "$".into(), "$".into()),
    };
    let site = w.add(format!(
        "IFCSITE({},$,'Site',$,$,#{site_at},{footprint},$,.ELEMENT.,{lat},{lon},{elevation},$,$)",
        w.spatial(SITE, m.spatial_guids.site)
    ));
    if !plots.is_empty() {
        let total = plots.iter().map(|(_, pl)| geom::area(&pl.points).abs()).sum::<f64>() / 1e6;
        let area = w.add(format!("IFCPROPERTYSINGLEVALUE('TotalArea',$,IFCAREAMEASURE({}),$)", real(total)));
        w.define(site, "Pset_SiteCommon", &[area], (PLOT_PROPERTIES, PLOT_DEFINES), 0);
        let mut metadata = Vec::new();
        for key in ["Names", "Guids", "Levels"] {
            let values: Vec<String> = plots
                .iter()
                .map(|(id, pl)| {
                    let value = match key {
                        "Names" => pl.name.clone(),
                        "Guids" => m.guid(*id).to_string(),
                        _ => pl.level.to_string(),
                    };
                    let kind = if key == "Names" { "IFCTEXT" } else { "IFCLABEL" };
                    format!("{kind}({})", s(&value))
                })
                .collect();
            metadata.push(w.add(format!("IFCPROPERTYLISTVALUE({},$,({}),$)", s(key), values.join(","))));
        }
        w.define(site, PROPERTY_LINES, &metadata, (PLOT_NAMES, PLOT_NAMES_DEFINES), 0);
    }
    let building_at = w.place(Some(site_at), (0.0, 0.0, 0.0), None);
    let building_name = info.map(|(_, i)| i.building.as_str()).filter(|b| !b.is_empty()).unwrap_or(&m.name);
    let address = match info.map(|(_, i)| i.address.as_str()).filter(|a| !a.trim().is_empty()) {
        Some(a) => {
            let lines: Vec<String> = a.lines().map(str::trim).filter(|l| !l.is_empty()).map(s).collect();
            format!("#{}", w.add(format!("IFCPOSTALADDRESS($,$,$,$,({}),$,$,$,$,$)", lines.join(","))))
        }
        None => "$".to_string(),
    };
    let building = w.add(format!(
        "IFCBUILDING({},$,{},$,$,#{building_at},$,$,.ELEMENT.,$,$,{address})",
        w.spatial(BUILDING, m.spatial_guids.building),
        s(building_name)
    ));
    if let Some((_, i)) = info {
        let props: Vec<u64> = crate::project_info::FIELDS
            .iter()
            .filter_map(|(key, label)| Some((*label, i.get(key).filter(|v| !v.is_empty())?)))
            .map(|(label, v)| w.text_property(label, None, v))
            .collect();
        if !props.is_empty() {
            w.define(project, PROJECT_INFO, &props, (INFO, INFO_DEFINES), 0);
        }
    }
    w.add(format!("IFCRELAGGREGATES({},$,$,$,#{project},(#{site}))", w.guid(AGGREGATES, PROJECT)));
    w.add(format!("IFCRELAGGREGATES({},$,$,$,#{site},(#{building}))", w.guid(AGGREGATES, SITE)));

    // Storeys: (entity, placement) by level.
    let mut storeys: BTreeMap<Guid, (u64, u64)> = BTreeMap::new();
    for (id, l) in m.levels() {
        let at = w.place(Some(building_at), (0.0, 0.0, l.elevation), None);
        let st = w.add(format!("IFCBUILDINGSTOREY({},$,{},$,$,#{at},$,$,.ELEMENT.,{})", w.guid(STOREY, id), s(&l.name), real(l.elevation)));
        storeys.insert(m.guid(id), (st, at));
    }
    let all: Vec<u64> = storeys.values().map(|(st, _)| *st).collect();
    if !all.is_empty() {
        w.add(format!("IFCRELAGGREGATES({},$,$,$,#{building},({}))", w.guid(AGGREGATES, BUILDING), refs(&all)));
    }
    grids(&mut w, m, building, building_at, axis);

    let mut contained: BTreeMap<Guid, Vec<u64>> = BTreeMap::new();
    // The components in each room, by the room's id: contained in their storey, and referenced in its space too.
    let mut in_rooms: BTreeMap<Id, Vec<u64>> = BTreeMap::new();
    let mut spaces: BTreeMap<Guid, Vec<u64>> = BTreeMap::new();
    // Each element's own entity, for what it holds of the project's parameters.
    let mut products: BTreeMap<Id, u64> = BTreeMap::new();
    // The project's information is the project, for its values of the project's parameters.
    if let Some((id, _)) = info {
        products.insert(id, project);
    }
    // Walls as (entity, placement), for the openings in them.
    let mut placed: BTreeMap<Id, (u64, u64)> = BTreeMap::new();
    // Floors, ceilings and roofs as (entity, placement, its height), for the shafts through them.
    let mut hosts: BTreeMap<Id, (u64, u64, f64)> = BTreeMap::new();
    // Stairs and ramps as (entity, placement, its height, its parts), for the railings along them.
    let mut wholes: BTreeMap<Id, (u64, u64, f64, Vec<u64>)> = BTreeMap::new();
    // Reinforcing bars as (level, host, entity): aggregated to their host, else in their level.
    let mut bars: Vec<(Guid, Option<Id>, u64)> = Vec::new();
    // And by the steel they are of.
    let mut steels: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    // Each component's shared nested instances (T6b), written as elements of their own: its parts, aggregated into it.
    // Embedded definitions may differ from the project library in older files. Use their content
    // only when needed to distinguish same-named types; visiting another placement reuses the key.
    let mut embedded_types = family_metadata::Definitions::default();
    let mut nested_parts: BTreeMap<Id, Vec<u64>> = BTreeMap::new();
    // Framed walls' and floors' members, by their host: its parts.
    let mut framed: Vec<(Id, Vec<u64>)> = Vec::new();
    // The runs in each system, by its name, for the IfcSystem they are assigned to.
    let mut systems: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    // The boards on each distribution system, by its name, for the IfcDistributionSystem they are assigned to.
    let mut distribution: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    // A member's net volume by the rules of `quantities`, which the schedule's Volume follows too.
    let net_of = |id, e: &Element| quantities::take(m, rooms.quantities(), rooms.takeoff(), id, e).map(|t| t.volume_m3);
    for (&id, e) in &m.elements {
        match e {
            Element::Wall(wl) if crate::curtain::pattern(m, wl).is_some() => {
                let Some(&(_, storey)) = storeys.get(&wl.level) else { continue };
                let ent = curtain_wall(&mut w, m, id, wl, storey);
                contained.entry(wl.level).or_default().push(ent);
                products.insert(id, ent);
            }
            Element::Wall(wl) => {
                let Some(&(_, storey)) = storeys.get(&wl.level) else { continue };
                let (path, base) = (Axis::of(wl), m.own_base(wl));
                // Placed at its start, along the way it sets off: its axis, outline and openings in that frame.
                let u = path.tangent(0.0);
                let local = |p: P2| P2((p - wl.start).dot(u), (p - wl.start).dot(u.perp()));
                let at = w.place(Some(storey), (wl.start.0, wl.start.1, wl.base_offset), Some(u));
                let pts: Vec<u64> = path.points(0.0, path.length(), 0.0).into_iter().map(|p| w.point(local(p))).collect();
                let line = w.add(format!("IFCPOLYLINE(({}))", refs(&pts)));
                let axis_rep = w.add(format!("IFCSHAPEREPRESENTATION(#{axis},'Axis','Curve2D',(#{line}))"));
                // Its outline swept up, mitred where it joins others as the plan's is; attached to a roof or a floor, with an
                // edited profile, or taller than what it joins, a closed shell for each of its prisms.
                // Its joins can leave a wall shorter than its neighbours are thick no body over some of its height, or none at all.
                let mut reach: Option<(f64, f64)> = None;
                let mut reaches = |z: f64| reach = Some(reach.map_or((z, z), |(lo, hi)| (lo.min(z), hi.max(z))));
                let (lofted, plain) = (
                    walls::slant::lofted(m, id, None),
                    wl.attach_top.is_none()
                        && wl.attach_base.is_none()
                        && wl.profile.is_empty()
                        && walls::cap_heights(m, id, None).is_empty(),
                );
                let pieces = if lofted { walls::slant::pieces(m, id, false, None) } else { Vec::new() };
                let prisms = if lofted || plain { Vec::new() } else { walls::prisms(m, id, false) };
                let shape = if !pieces.is_empty() {
                    // Slanted, or joined to a slanted wall: the pieces it is lofted from, each a closed face set in its frame.
                    pieces.iter().flatten().flatten().for_each(|p| reaches(p[2] - base));
                    let sets: Vec<u64> = pieces
                        .iter()
                        .map(|piece| {
                            let tris: Vec<[P3; 3]> = piece
                                .iter()
                                .map(|t| {
                                    t.map(|p| {
                                        let l = local(P2(p[0], p[1]));
                                        [l.0, l.1, p[2] - base]
                                    })
                                })
                                .collect();
                            w.faceset(&tris)
                        })
                        .collect();
                    let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{},({}))", w.body, w.meshed(), refs(&sets)));
                    w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep},#{axis_rep}))"))
                } else if prisms.is_empty() {
                    // Nothing left of it, it is written whole, its ends square: a representation holds at least one item, and with
                    // no body other programs would lose the wall.
                    let outline = if plain && !lofted { walls::outline(m, id) } else { walls::square_outline(m, wl) };
                    let outline: Vec<P2> = outline.into_iter().map(local).collect();
                    let profile = w.profile(&outline, &[]);
                    w.body(profile, 0.0, m.own_top(wl) - base, &[axis_rep])
                } else {
                    let breps: Vec<u64> = prisms
                        .iter()
                        .map(|p| {
                            let mut ring = p.ring.clone();
                            if geom::area(&ring) < 0.0 {
                                ring.reverse();
                            }
                            let up = |q: &P2, plane: &walls::Plane| {
                                let l = local(*q);
                                [l.0, l.1, plane.at(*q) - base]
                            };
                            let (bottom, top): (Vec<_>, Vec<_>) = ring.iter().map(|q| (up(q, &p.bottom), up(q, &p.top))).unzip();
                            bottom.iter().chain(&top).for_each(|q| reaches(q[2]));
                            w.shell(&bottom, &top)
                        })
                        .collect();
                    let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','Brep',({}))", w.body, refs(&breps)));
                    w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep},#{axis_rep}))"))
                };
                let ent = w.add(format!(
                    "IFCWALL({},$,{},$,{},#{at},#{shape},'{id}',.STANDARD.)",
                    w.guid(ELEMENT, id),
                    s(&wl.type_name),
                    s(&wl.type_name)
                ));
                contained.entry(wl.level).or_default().push(ent);
                let mut props = vec![w.text_property("Location", None, wl.location.name())];
                for (name, to) in [("AttachTop", wl.attach_top), ("AttachBase", wl.attach_base)] {
                    if let Some(to) = to.and_then(|g| m.elements.id(g)) {
                        let global = w.guid(ELEMENT, to);
                        props.push(w.add(format!("IFCPROPERTYSINGLEVALUE({},$,IFCIDENTIFIER({global}),$)", s(name))));
                    }
                }
                // What of its height its body doesn't show, for the import to read; an attached end or an edited profile says its own.
                if let Some((lo, hi)) = reach.filter(|_| wl.profile.is_empty()) {
                    let top = m.own_top(wl) - base;
                    if wl.attach_base.is_none() && lo > 1e-3 {
                        props.push(w.typed_property("Base", "IFCLENGTHMEASURE", &real(0.0)));
                    }
                    if wl.attach_top.is_none() && hi < top - 1e-3 {
                        props.push(w.typed_property("Top", "IFCLENGTHMEASURE", &real(top)));
                    }
                }
                w.define(ent, WALL, &props, (WALLED, WALLED_DEFINES), id);
                products.insert(id, ent);
                placed.insert(id, (ent, at));
                // Its sweeps, each a product of its own covering it.
                let swept = wall_sweeps(m, id, wl);
                if !swept.is_empty() {
                    let (standing, parts) = w.sweeps(m, id, ent, storey, m.elevation(wl.level), swept);
                    contained.entry(wl.level).or_default().extend(standing);
                    if !parts.is_empty() {
                        framed.push((id, parts));
                    }
                }
                w.typed("IFCWALLTYPE", ".STANDARD.", &wl.type_name, ent);
                let values = wall_quantities(m, id, wl);
                w.quantities(ent, "Qto_WallBaseQuantities", &values, id);
                // Framed, its members are its parts; it keeps its own body, the whole wall, as an assembly's does.
                if m.wall_framing(wl).is_some()
                    && let Ok(Some(f)) = crate::framing::wall(m, id)
                {
                    framed.push((id, w.members(m, id, &f, at, base)));
                }
            }
            Element::Floor(f) => {
                let Some(&(_, storey)) = storeys.get(&f.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                // Level, its outline less its openings swept up to its top; sloped or shaped, a shell round each
                // piece of it.
                // No view: the last phase's composition and top.
                let depth = m.floor_depth_at(f, None);
                let top = m.floor_top_at(f, None);
                // The top as the layer set's usage below already has it: a
                // demolished top layer inherited past its phase took it down.
                let offset = m.floor_top_offset_at(f, None);
                let level = top.g == P2(0.0, 0.0) && f.shape.is_empty();
                let solid = m.shape_solid(f);
                let shape = if level {
                    let profile = w.profile(&f.boundary, &f.openings);
                    w.body(profile, offset - depth, depth, &[])
                } else if let Some(solid) = &solid {
                    let brep = w.polyhedron(solid, m.elevation(f.level));
                    w.solid(&[brep], &[])
                } else {
                    let faces: Vec<Vec<P3>> = m.floor_slabs(f).into_iter().map(|(face, _)| face).collect();
                    w.breps(&faces, m.elevation(f.level), depth)
                };
                // Paving is a slab of its own kind: IFC4 has no PAVING among a slab's (IFC4.3 has), so it is user defined.
                let (kind, object_type) =
                    if f.hardscape.is_some() { (".USERDEFINED.", "'PAVING'".to_string()) } else { (".FLOOR.", s(&f.type_name)) };
                let ent =
                    w.add(format!("IFCSLAB({},$,{},$,{object_type},#{at},#{shape},'{id}',{kind})", w.guid(ELEMENT, id), s(&f.type_name),));
                contained.entry(f.level).or_default().push(ent);
                products.insert(id, ent);
                hosts.insert(id, (ent, at, m.elevation(f.level)));
                w.typed("IFCSLABTYPE", if f.hardscape.is_some() { ".NOTDEFINED." } else { ".FLOOR." }, &f.type_name, ent);
                if f.structural {
                    w.load_bearing(ent, "Pset_SlabCommon", id);
                }
                // A level slab measures as its outline less its openings and the shafts through it, through its depth; a
                // sloped or shaped one has no one plan area to give, so its depth, and its volumes: its plan through its
                // depth plumb, as its underside follows its top.
                let gross = geom::area(&f.boundary).abs();
                let net = m.plan_area(id).unwrap_or(gross);
                let net_volume = m.volume(id).unwrap_or(net * depth);
                let values = if level {
                    vec![
                        ("Width", "LENGTH", depth),
                        ("Perimeter", "LENGTH", perimeter(&f.boundary)),
                        ("GrossArea", "AREA", gross / 1e6),
                        ("NetArea", "AREA", net / 1e6),
                        ("GrossVolume", "VOLUME", gross * depth / 1e9),
                        ("NetVolume", "VOLUME", net_volume / 1e9),
                    ]
                } else {
                    // A shaped one's, its solid's: under a variable layer its underside is level, so its depth isn't one.
                    let gross_volume = match &solid {
                        Some(_) => m.shape_solid_over(f, &[]).map_or(gross * depth, |s| crate::model::volume(&s)),
                        None => gross * depth,
                    };
                    vec![
                        ("Width", "LENGTH", depth),
                        ("GrossVolume", "VOLUME", gross_volume / 1e9),
                        ("NetVolume", "VOLUME", net_volume / 1e9),
                    ]
                };
                w.quantities(ent, "Qto_SlabBaseQuantities", &values, id);
                // Framed, its members are its parts, placed in its own placement; it keeps its own body, the whole slab.
                if m.floor_framing(f).is_some()
                    && let Ok(Some(framing)) = crate::framing::floor::floor(m, id)
                {
                    framed.push((id, w.members(m, id, &framing, at, m.elevation(f.level))));
                }
            }
            Element::Toposolid(t) => {
                let Some(&(_, storey)) = storeys.get(&t.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let thickness = m.toposolid_thickness(t);
                // Its top's planes and the solid under them: a closed Brep, as Revit writes a terrain slab.
                let shape = match m.toposolid_solid(t) {
                    Some(solid) => {
                        let brep = w.polyhedron(&solid, m.elevation(t.level));
                        w.solid(&[brep], &[])
                    }
                    // With sub-divisions, its slabs: each its own rise, a host's thinner under a sub-division.
                    None => {
                        let base = m.elevation(t.level);
                        let lower = |face: Vec<[f64; 3]>| face.into_iter().map(|p| [p[0], p[1], p[2] - base]).collect::<Vec<_>>();
                        let breps: Vec<u64> = m.toposolid_slabs(t).iter().map(|s| w.shell(&lower(s.floor()), &lower(s.roof()))).collect();
                        w.solid(&breps, &[])
                    }
                };
                // Terrain: a geographic element, which IFC2x3, having none, takes as a proxy of the same object type.
                let ent = w.add(format!(
                    "IFCGEOGRAPHICELEMENT({},$,{},$,{},#{at},#{shape},'{id}',.TERRAIN.)",
                    w.guid(ELEMENT, id),
                    s(&t.name),
                    s(TERRAIN)
                ));
                contained.entry(t.level).or_default().push(ent);
                products.insert(id, ent);
                hosts.insert(id, (ent, at, m.elevation(t.level)));
                let gross = m.toposolid_area(t);
                let volume = m.toposolid_volume(t);
                let values = [
                    ("Width", "LENGTH", thickness),
                    ("Perimeter", "LENGTH", perimeter(&t.boundary)),
                    ("GrossArea", "AREA", gross / 1e6),
                    ("NetArea", "AREA", gross / 1e6),
                    ("GrossVolume", "VOLUME", volume / 1e9),
                    ("NetVolume", "VOLUME", volume / 1e9),
                ];
                // IFC has no quantity set of a geographic element's: these go by the name any element's may.
                w.quantities(ent, TERRAIN_QUANTITIES, &values, id);
                // Its curbs: one product, a kerb. IFC4.3 has `IfcKerb`; IFC4 and IFC2x3 have none, so every schema takes
                // a proxy whose object type says what it is.
                let stretches = crate::site::path::stretches(m, t);
                let sets: Vec<u64> = stretches
                    .iter()
                    .map(|st| {
                        crate::site::path::solid(st)
                            .into_iter()
                            .map(|tri| tri.map(|p| [p[0], p[1], p[2] - m.elevation(t.level)]))
                            .collect::<Vec<_>>()
                    })
                    .filter(|tris| !tris.is_empty())
                    .map(|tris| w.faceset(&tris))
                    .collect();
                if !sets.is_empty() {
                    let kerb_at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                    let kerb_shape = w.tessellated(&sets);
                    let kerb = w.add(format!(
                        "IFCBUILDINGELEMENTPROXY({},$,{},$,'Kerb',#{kerb_at},#{kerb_shape},'{id}',.USERDEFINED.)",
                        w.guid(KERB, id),
                        s(&format!("{} kerb", t.name))
                    ));
                    contained.entry(t.level).or_default().push(kerb);
                    let run: f64 = stretches.iter().map(|st| P2(st.a[0], st.a[1]).dist(P2(st.b[0], st.b[1]))).sum();
                    w.quantities(kerb, TERRAIN_QUANTITIES, &[("Length", "LENGTH", run)], id + (1 << 40));
                }
            }
            // A toposurface: terrain with no thickness, its triangles as they are, an open surface. It stands on no level:
            // it goes in the lowest storey, placed from it.
            Element::Toposurface(t) => {
                let Some((level, &(_, storey))) = storeys.iter().min_by(|a, b| m.elevation(*a.0).total_cmp(&m.elevation(*b.0))) else {
                    continue;
                };
                let base = m.elevation(*level);
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let tris: Vec<[P3; 3]> = t.mesh().into_iter().map(|tri| tri.map(|p| [p[0], p[1], p[2] - base])).collect();
                let item = w.surface(&tris);
                let kind = if w.schema == Schema::Ifc2x3 { "'SurfaceModel'" } else { "'Tessellation'" };
                let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{kind},(#{item}))", w.body));
                let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
                let ent = w.add(format!(
                    "IFCGEOGRAPHICELEMENT({},$,{},$,{},#{at},#{shape},'{id}',.TERRAIN.)",
                    w.guid(ELEMENT, id),
                    s(&t.name),
                    s(TERRAIN)
                ));
                contained.entry(*level).or_default().push(ent);
                products.insert(id, ent);
                w.quantities(ent, TERRAIN_QUANTITIES, &[("GrossArea", "AREA", t.area() / 1e6)], id);
            }
            // A downspout: a pipe segment, bent at its elbows, so its body is a closed face set.
            Element::Downspout(d) => {
                let (Some(&(_, storey)), Ok(shape)) = (storeys.get(&d.level), crate::downspout::shape(m, d)) else { continue };
                let base = m.elevation(d.level);
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let tris: Vec<[P3; 3]> = shape.tris().into_iter().map(|t| t.map(|p| [p[0], p[1], p[2] - base])).collect();
                let item = w.faceset(&tris);
                let material = m.types.downspout.get(&d.type_name).map(|t| t.material.as_str()).filter(|x| !x.is_empty());
                let made = material.map(|x| w.material_style(m, x));
                if let Some((_, Some(style))) = made {
                    w.add(format!("IFCSTYLEDITEM(#{item},(#{style}),$)"));
                }
                let body = w.tessellated(&[item]);
                let ent = w.add(format!(
                    "IFCPIPESEGMENT({},$,{},$,{},#{at},#{body},'{id}',.RIGIDSEGMENT.)",
                    w.guid(ELEMENT, id),
                    s(&d.type_name),
                    s("Downspout")
                ));
                contained.entry(d.level).or_default().push(ent);
                products.insert(id, ent);
                w.typed("IFCPIPESEGMENTTYPE", ".RIGIDSEGMENT.", &d.type_name, ent);
                if let Some((material, _)) = made {
                    w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{material})", w.guid(RUN_MATERIALS, id)));
                }
                let values = [("Length", "LENGTH", shape.length()), ("GrossCrossSectionArea", "AREA", shape.area() / 1e6)];
                w.quantities(ent, "Qto_PipeSegmentBaseQuantities", &values, id);
            }
            // A truss, and each of a run of them: an assembly of its pieces, each a member swept across it from its outline.
            Element::Truss(t) => {
                let Some(ty) = m.types.truss.get(&t.type_name) else { continue };
                let (Some(&(_, storey)), Some(worked)) = (storeys.get(&t.level), crate::truss::worked(m, id)) else { continue };
                let Ok(laid) = worked.as_ref() else { continue };
                let base = m.elevation(t.level);
                for (i, crate::truss::Placed { number, truss: t, shape }) in laid.places.iter().enumerate() {
                    let at = w.place(Some(storey), (t.start.0, t.start.1, 0.0), Some(t.along()));
                    let key = w.truss_key(id, *number);
                    let (own, tag) = if *number == 1 {
                        (w.guid(ELEMENT, id), id.to_string())
                    } else {
                        (w.guid(TRUSS_PLACE, key), format!("{id}-{number}"))
                    };
                    let ent = w.add(format!(
                        "IFCELEMENTASSEMBLY({own},$,{},$,{},#{at},$,{},.FACTORY.,.TRUSS.)",
                        s(&t.type_name),
                        s(&t.type_name),
                        s(&tag)
                    ));
                    contained.entry(t.level).or_default().push(ent);
                    w.typed("IFCELEMENTASSEMBLYTYPE", ".TRUSS.", &t.type_name, ent);
                    let pieces = w.truss_pieces(m, key, (ty, t, shape), at, base);
                    let values = [("Length", "LENGTH", t.span()), ("Height", "LENGTH", shape.outline.height())];
                    if i == 0 {
                        products.insert(id, ent);
                        framed.push((id, pieces));
                        w.quantities(ent, "BaseQuantities", &values, id);
                    } else {
                        w.add(format!("IFCRELAGGREGATES({},$,$,$,#{ent},({}))", w.guid(TRUSS_PARTS, key), refs(&pieces)));
                        w.quantities(ent, "BaseQuantities", &values, key);
                    }
                }
            }
            Element::Ceiling(c) => {
                let Some(&(_, storey)) = storeys.get(&c.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                // Its outline less its openings swept up through its thickness; a sloped one a shell round each piece, as a roof.
                let shape = if c.sloped() {
                    let elevation = m.elevation(c.level);
                    let breps: Vec<u64> = m.ceiling_slabs(c).iter().map(|(face, rise)| w.brep(face, elevation, *rise)).collect();
                    w.solid(&breps, &[])
                } else {
                    let profile = w.profile(&c.boundary, &c.openings);
                    w.body(profile, m.ceiling_bottom_offset_at(c, None), m.ceiling_thickness(c), &[])
                };
                let ent = w.add(format!(
                    "IFCCOVERING({},$,{},$,{},#{at},#{shape},'{id}',.CEILING.)",
                    w.guid(ELEMENT, id),
                    s(&c.type_name),
                    s(&c.type_name)
                ));
                contained.entry(c.level).or_default().push(ent);
                products.insert(id, ent);
                w.typed("IFCCOVERINGTYPE", ".CEILING.", &c.type_name, ent);
                hosts.insert(id, (ent, at, m.elevation(c.level)));
                let areas = m.areas(id).unwrap_or_default();
                let volume = m.quantities(id).map_or(0.0, |q| q.volume);
                let values = [
                    ("Width", "LENGTH", m.ceiling_thickness(c)),
                    ("GrossArea", "AREA", if c.sloped() { areas.net + areas.openings } else { geom::area(&c.boundary).abs() } / 1e6),
                    ("NetArea", "AREA", areas.net / 1e6),
                    ("NetVolume", "VOLUME", volume / 1e9),
                ];
                w.quantities(ent, "Qto_CoveringBaseQuantities", &values, id);
            }
            // A soffit is the eave's ceiling outside: a covering, as a ceiling is, its slabs under its top, sloped or level.
            Element::Soffit(so) => {
                let Some(&(_, storey)) = storeys.get(&so.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let slabs = m.soffit_slabs(so);
                let faces: Vec<Vec<P3>> = slabs.iter().map(|(face, _)| face.clone()).collect();
                let rise = slabs.first().map_or(0.0, |(_, rise)| *rise);
                let shape = w.breps(&faces, m.elevation(so.level), rise);
                let ent = w.add(format!(
                    "IFCCOVERING({},$,{},$,{},#{at},#{shape},'{id}',.USERDEFINED.)",
                    w.guid(ELEMENT, id),
                    s(&so.type_name),
                    s("Soffit")
                ));
                contained.entry(so.level).or_default().push(ent);
                products.insert(id, ent);
                hosts.insert(id, (ent, at, m.elevation(so.level)));
                let values = [
                    ("Width", "LENGTH", m.soffit_thickness(so)),
                    ("GrossArea", "AREA", geom::area(&so.boundary).abs() / 1e6),
                    (
                        "NetArea",
                        "AREA",
                        (geom::area(&so.boundary).abs() - so.openings.iter().map(|o| geom::area(o).abs()).sum::<f64>()) / 1e6,
                    ),
                ];
                w.quantities(ent, "Qto_CoveringBaseQuantities", &values, id);
            }
            Element::Room(r) => {
                let Some(&(_, storey)) = storeys.get(&r.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                // A room that isn't enclosed has no shape to give.
                // As tall as its upper limit and offsets make it, from its base offset; in its colour on plans, if it has one.
                let height = m.room_height(r);
                let shape = match rooms.region(r) {
                    Some(region) => {
                        let profile = w.profile(&region.outer, &region.holes);
                        let style = m.room_colour(r).map(|c| w.surface_style("$", c, "$"));
                        format!("#{}", w.bodies(&[(profile, r.base_offset, height)], &[], style))
                    }
                    None => "$".into(),
                };
                let ent = w.add(format!(
                    "IFCSPACE({},$,{},$,$,#{at},{shape},{},.ELEMENT.,.SPACE.,$)",
                    w.guid(ELEMENT, id),
                    s(&r.number),
                    s(&r.name)
                ));
                // Its areas both ways: gross at the walls' centre lines, net at their faces.
                if let (Some(gross), Some(net)) = (rooms.region_at(r, RoomArea::Centre), rooms.region_at(r, RoomArea::Finish)) {
                    let values = [
                        ("Height", "LENGTH", height),
                        ("GrossPerimeter", "LENGTH", gross.perimeter()),
                        ("NetPerimeter", "LENGTH", net.perimeter()),
                        ("GrossFloorArea", "AREA", gross.area() / 1e6),
                        ("NetFloorArea", "AREA", net.area() / 1e6),
                        ("GrossVolume", "VOLUME", gross.area() * height / 1e9),
                        ("NetVolume", "VOLUME", net.area() * height / 1e9),
                    ];
                    w.quantities(ent, "Qto_SpaceBaseQuantities", &values, id);
                }
                spaces.entry(r.level).or_default().push(ent);
                products.insert(id, ent);
            }
            // A mass: a proxy of object type `Mass`, as Revit writes them, its footprint swept up from its base to its top; lofted,
            // a closed face set, with a property set to say which corner pairs with which.
            Element::Mass(ms) => {
                let Some(&(_, storey)) = storeys.get(&ms.level) else { continue };
                let (bottom, top) = m.span(ms.level, ms.base_offset, ms.top_level, ms.height);
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let footprint = ms.footprint();
                let crown = ms.lofted().then(|| ms.top_ring());
                let shape = if let Some(crown) = &crown {
                    let skin = crate::massing::tris(&footprint, crown, (ms.base_offset, ms.base_offset + top - bottom));
                    let set = w.faceset(&skin);
                    w.tessellated(&[set])
                } else {
                    let profile = w.profile(&footprint, &[]);
                    w.body(profile, ms.base_offset, top - bottom, &[])
                };
                let ent = w.add(format!(
                    "IFCBUILDINGELEMENTPROXY({},$,{},$,'Mass',#{at},#{shape},'{id}',.USERDEFINED.)",
                    w.guid(ELEMENT, id),
                    s(&ms.name)
                ));
                if let Some(crown) = crown {
                    let loft = serde_json::json!({"bottom": footprint, "top": crown}).to_string();
                    let prop = w.text_property("Loft", None, &loft);
                    w.define(ent, LOFT, &[prop], (LOFTED, LOFTED_DEFINES), id);
                }
                contained.entry(ms.level).or_default().push(ent);
                products.insert(id, ent);
            }
            // A structural column and an isolated footing are written as a column is, a footing as an IfcFooting; what is
            // structural says it carries load.
            Element::Column(col) | Element::StructuralColumn(col) | Element::Footing(col) => {
                let (Some(&(_, storey)), Some(t)) = (storeys.get(&col.level), m.column_type(e)) else { continue };
                if let Some(ent) = w.built_up(m, id, e, storey, net_of(id, e)) {
                    w.member_set(m, id, e, ent);
                    contained.entry(col.level).or_default().push(ent);
                    products.insert(id, ent);
                    continue;
                }
                let (bottom, top) = m.column_span(e);
                // Its body starts where the column does: on what it is attached to, else at its level and offset.
                let at = w.place(Some(storey), (col.at.0, col.at.1, bottom - m.elevation(col.level)), Some(heading(col.angle)));
                // Its section is its type's, which the type's material profile set holds too.
                let section = Section::new(t.width, t.depth, t.round).with_profile(t.profile.as_ref());
                let profile = w.section_profile(section.clone());
                let shape = w.body(profile, 0.0, top - bottom, &[]);
                let (class, kind) =
                    if matches!(e, Element::Footing(_)) { ("IFCFOOTING", ".PAD_FOOTING.") } else { ("IFCCOLUMN", ".COLUMN.") };
                let ent = w.add(format!(
                    "{class}({},$,{},$,{},#{at},#{shape},'{id}',{kind})",
                    w.guid(ELEMENT, id),
                    s(&col.type_name),
                    s(&col.type_name)
                ));
                contained.entry(col.level).or_default().push(ent);
                products.insert(id, ent);
                w.member_set(m, id, e, ent);
                match e {
                    Element::StructuralColumn(_) => w.load_bearing(ent, "Pset_ColumnCommon", id),
                    Element::Footing(_) => w.load_bearing(ent, "Pset_FootingCommon", id),
                    _ => {}
                }
                // Placed by the middle of its section: the mid-depth centre, 5.
                if matches!(e, Element::Footing(_)) {
                    w.typed_member("IFCFOOTINGTYPE", ".PAD_FOOTING.", &col.type_name, (section, t.material.clone()), 5, ent);
                    let area = if t.round { std::f64::consts::PI * t.width * t.width / 4.0 } else { t.width * t.depth };
                    let volume = area * (top - bottom) / 1e9;
                    let values = [
                        ("Length", "LENGTH", t.width),
                        ("Width", "LENGTH", if t.round { t.width } else { t.depth }),
                        ("Height", "LENGTH", top - bottom),
                        ("GrossVolume", "VOLUME", volume),
                        ("NetVolume", "VOLUME", net_of(id, e).unwrap_or(volume)),
                    ];
                    w.quantities(ent, "Qto_FootingBaseQuantities", &values, id);
                } else {
                    w.typed_member("IFCCOLUMNTYPE", ".COLUMN.", &col.type_name, (section, t.material.clone()), 5, ent);
                    let values = member_quantities(t.width, t.depth, t.round, top - bottom, t.profile.as_ref(), net_of(id, e));
                    w.quantities(ent, "Qto_ColumnBaseQuantities", &values, id);
                }
            }
            // A framing member: its box swept from its start along its axis, its section's x along its width and y along its
            // depth. A stud is an IfcMember, a joist an IfcBeam, a rafter or a ridge an IfcBeam whose object type says which.
            Element::FramingMember(mb) => {
                use crate::framing::Role;
                let (Some(level), Some((axis, _))) = (m.level_of(e), crate::commands::unit3(mb.axis())) else { continue };
                let Some(&(_, storey)) = storeys.get(&level) else { continue };
                let elevation = m.elevation(level);
                let at = w.place(Some(storey), (mb.start[0], mb.start[1], mb.start[2] - elevation), None);
                let (wide, deep) = (mb.full_width(), mb.full_depth());
                let profile = w.rectangle(P2(-wide / 2.0, -deep / 2.0), P2(wide, deep));
                let along = w.aim(axis, mb.width_axis);
                let shape = w.body_along(profile, along, mb.length());
                let (class, kind, object) = match mb.role {
                    Role::Joist | Role::Rim | Role::Trimmer => ("IFCBEAM", ".JOIST.", None),
                    Role::Rafter => ("IFCBEAM", ".BEAM.", Some("Rafter")),
                    Role::Ridge => ("IFCBEAM", ".BEAM.", Some("Ridge")),
                    Role::Stud | Role::King | Role::Jack | Role::Cripple => ("IFCMEMBER", ".STUD.", None),
                    Role::BottomPlate | Role::TopPlate | Role::Sill => ("IFCMEMBER", ".PLATE.", None),
                    Role::Header | Role::Blocking | Role::Web | Role::EndPost => ("IFCMEMBER", ".MEMBER.", None),
                    Role::TopChord | Role::BottomChord => ("IFCMEMBER", ".CHORD.", None),
                };
                let role = s(mb.role.name());
                let object = s(object.unwrap_or(mb.role.name()));
                // Its GlobalId comes from its host's or its system's GUID and its key, so it stays while the member does.
                let owner = mb
                    .host
                    .or_else(|| {
                        mb.system.and_then(|g| m.elements.get(g)).and_then(|e| match e {
                            Element::FramingSystem(sys) => sys.host,
                            _ => None,
                        })
                    })
                    .or(mb.system);
                let key = mb.key.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
                let base =
                    owner.and_then(|g| m.elements.id(g)).map_or_else(|| fold(m.guid(id)), |hid| w.own.get(&hid).map_or(hid, |g| fold(*g)));
                let ent = w.add(format!(
                    "{class}({},$,{role},$,{object},#{at},#{shape},{},{kind})",
                    w.guid(FRAMING_MEMBER, mix(base ^ key)),
                    s(&mb.key)
                ));
                contained.entry(level).or_default().push(ent);
                products.insert(id, ent);
                let mut values = vec![
                    ("Length", "LENGTH", mb.length()),
                    ("Width", "LENGTH", wide),
                    ("Depth", "LENGTH", deep),
                    ("Volume", "VOLUME", mb.volume() / 1e9),
                ];
                if let Some(mass) = mb.mass() {
                    values.push(("GrossWeight", "WEIGHT", mass));
                }
                let quantities = if matches!(class, "IFCBEAM") { "Qto_BeamBaseQuantities" } else { "Qto_MemberBaseQuantities" };
                w.quantities(ent, quantities, &values, id);
                if !mb.material.trim().is_empty() {
                    let material = w.material(m, &mb.material);
                    w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{material})", w.guid(FRAMING_MATERIALS, id)));
                }
            }
            // A run: its section swept along its axis, in its material, a member of the system it is in.
            // See the plan and the 3D view for its joints: the file keeps the line and the section a reader
            // comes back to, whatever the mitres show on screen.
            crate::model::run_arm!(r) => {
                // A curb that bends, is turned over or is cut at a corner: the surface it is drawn with, in its storey's place.
                let bent = crate::site::curb::Swept::of(m, e).filter(|b| !b.straight());
                if let Some(b) = bent {
                    let (Some(&(_, storey)), Some(t), Some((class, kind))) =
                        (storeys.get(&r.level), m.run_type(e), crate::runs::ifc(e.category()))
                    else {
                        continue;
                    };
                    let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                    let down = m.elevation(r.level);
                    let tris: Vec<[P3; 3]> = b.mesh().0.into_iter().map(|t| t.map(|p| [p[0], p[1], p[2] - down])).collect();
                    let body = w.faceset(&tris);
                    let shape = w.tessellated(&[body]);
                    let ent =
                        w.add(format!("{class}({},$,{},$,'CURB',#{at},#{shape},'{id}',{kind})", w.guid(ELEMENT, id), s(&r.type_name)));
                    contained.entry(r.level).or_default().push(ent);
                    products.insert(id, ent);
                    w.typed(&format!("{class}TYPE"), kind, &r.type_name, ent);
                    if !t.material.is_empty() {
                        let material = w.material(m, &t.material);
                        w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{material})", w.guid(RUN_MATERIALS, id)));
                    }
                    if !r.system.is_empty() {
                        systems.entry(&r.system).or_default().push(ent);
                    }
                    let props = [w.text_property("Justification", None, r.justify.word()), w.text_property("Category", None, e.category())];
                    w.define(ent, RUN, &props, (RUN_PROPERTIES, RUN_DEFINES), id);
                    continue;
                }
                // A straight one along a host's edge is a run like any other.
                let geom = m.run_type(e).map(|t| crate::runs::Geom::of(m, r, t));
                let (Some(&(_, storey)), Some(t), Some(g), Some((class, kind))) =
                    (storeys.get(&r.level), m.run_type(e), geom, crate::runs::ifc(e.category()))
                else {
                    continue;
                };
                if matches!(e, Element::Beam(_))
                    && let Some(ent) = w.built_up(m, id, e, storey, net_of(id, e))
                {
                    w.member_set(m, id, e, ent);
                    contained.entry(r.level).or_default().push(ent);
                    products.insert(id, ent);
                    if !r.system.is_empty() {
                        systems.entry(r.system.as_str()).or_default().push(ent);
                    }
                    let props = [w.text_property("Justification", None, r.justify.word()), w.text_property("Category", None, e.category())];
                    w.define(ent, RUN, &props, (RUN_PROPERTIES, RUN_DEFINES), id);
                    continue;
                }
                // A routed run's body runs between its fittings' connectors (`routing::fitting`), as it is drawn.
                let mut g = crate::routing::fitting::drawn(m, id, &g).0;
                // One that follows the ground is a disk swept along each stretch of it.
                let path = crate::irrigation::follow::path(m, id, e);
                if let Some([a, .., b]) = path.as_deref() {
                    (g.a, g.b) = (*a, *b);
                }
                // Placed at the start of its centre line; its section's x across it, level, its y up.
                let at = w.place(Some(storey), (g.a[0], g.a[1], g.a[2] - m.elevation(r.level)), None);
                // A beam's section is its type's, which the type's material profile set holds too.
                let section = Section::new(g.width, g.depth, g.round).with_profile(t.profile.as_ref());
                let profile = if matches!(e, Element::Beam(_)) {
                    w.section_profile(section.clone())
                } else if g.round {
                    let c = w.point(P2(0.0, 0.0));
                    let centre = w.add(format!("IFCAXIS2PLACEMENT2D(#{c},$)"));
                    w.add(format!("IFCCIRCLEPROFILEDEF(.AREA.,$,#{centre},{})", real(g.width / 2.0)))
                } else {
                    w.rectangle(P2(0.0, 0.0), P2(g.width, g.depth))
                };
                let shape = if let Some(path) = &path {
                    let from: Vec<P3> = path.iter().map(|q| crate::view3d::sub(*q, g.a)).collect();
                    w.disks_along(&from, g.width / 2.0)
                } else {
                    let axis = crate::view3d::unit(crate::view3d::sub(g.b, g.a));
                    let across = if g.vertical() { [1.0, 0.0, 0.0] } else { crate::view3d::unit([-axis[1], axis[0], 0.0]) };
                    let along = w.aim(axis, across);
                    w.body_along(profile, along, g.length())
                };
                let ent = w.add(format!(
                    "{class}({},$,{},$,{},#{at},#{shape},'{id}',{kind})",
                    w.guid(ELEMENT, id),
                    s(&r.type_name),
                    // A curb and an irrigation pipe say what they are, since IFC4 has no class or type for them.
                    match e {
                        Element::Curb(_) => "'CURB'".to_string(),
                        Element::IrrigationPipe(_) => "'IRRIGATION'".to_string(),
                        _ => s(&r.type_name),
                    }
                ));
                contained.entry(r.level).or_default().push(ent);
                products.insert(id, ent);
                match e {
                    Element::Beam(_) => {
                        w.member_set(m, id, e, ent);
                        w.load_bearing(ent, "Pset_BeamCommon", id);
                        // Placed by the line its heights are on, the top, the middle or the bottom of its section.
                        let cardinal = cardinal_point(r.justify, g.vertical());
                        w.typed_member("IFCBEAMTYPE", ".BEAM.", &r.type_name, (section, t.material.clone()), cardinal, ent);
                        let values = member_quantities(g.width, g.depth, g.round, g.length(), t.profile.as_ref(), net_of(id, e));
                        w.quantities(ent, "Qto_BeamBaseQuantities", &values, id);
                    }
                    Element::StripFooting(_) => {
                        w.load_bearing(ent, "Pset_FootingCommon", id);
                        let area = if g.round { std::f64::consts::PI * g.width * g.width / 4.0 } else { g.width * g.depth };
                        let volume = area * g.length() / 1e9;
                        let values = [
                            ("Length", "LENGTH", g.length()),
                            ("Width", "LENGTH", g.width),
                            ("Height", "LENGTH", g.depth),
                            ("CrossSectionArea", "AREA", area / 1e6),
                            ("GrossVolume", "VOLUME", volume),
                            ("NetVolume", "VOLUME", net_of(id, e).unwrap_or(volume)),
                        ];
                        w.quantities(ent, "Qto_FootingBaseQuantities", &values, id);
                    }
                    // A pipe, duct, conduit, tray, wire or cable: its type is of the segment class it is written as, and it
                    // has that class's base quantities, its length along the ground where it follows it.
                    _ => {
                        w.typed(&format!("{class}TYPE"), kind, &r.type_name, ent);
                        let length = path.as_deref().map_or_else(|| g.length(), crate::rebar::length);
                        if let Some(&(_, set, section, surface)) = SEGMENT_QUANTITIES.iter().find(|(c, ..)| *c == class) {
                            let values = segment_quantities(section, surface, (g.width, g.depth, g.round), length);
                            w.quantities(ent, set, &values, id);
                        }
                    }
                }
                // A beam's material is in its type's material profile set; the others' is the material itself.
                if !t.material.is_empty() && !matches!(e, Element::Beam(_)) {
                    let material = w.material(m, &t.material);
                    w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{material})", w.guid(RUN_MATERIALS, id)));
                }
                let system = m.run_system(e.category(), r);
                if !system.is_empty() {
                    systems.entry(system).or_default().push(ent);
                }
                // Where its heights are on its section, and which category it is, for a reader that finds only a class.
                let props = [w.text_property("Justification", None, r.justify.word()), w.text_property("Category", None, e.category())];
                w.define(ent, RUN, &props, (RUN_PROPERTIES, RUN_DEFINES), id);
            }
            // A component: its category's element, named by its family and type as Revit names them,
            // each form a closed face set styled in its material's colour.
            Element::Component(cp) => {
                let (Some(&(_, storey)), Some(f)) = (storeys.get(&cp.level), m.families.get(&cp.family)) else { continue };
                let mut pieces = m.component_family_pieces(cp);
                // A fitting drawn one way at each detail level is written as its finest.
                if f.routing.is_some() {
                    pieces.retain(|p| p.vis.is_none_or(|v| v.fine));
                }
                if pieces.is_empty() {
                    continue;
                }
                // Its shared nested instances' solids are theirs, written below as elements of their own (T6b).
                let host_guid = m.guid(id);
                let shared = m.nested_in(host_guid);
                let theirs: Vec<Piece> = if shared.is_empty() {
                    Vec::new()
                } else {
                    let (theirs, own): (Vec<Piece>, Vec<Piece>) = pieces.into_iter().partition(|p| !p.nested.is_empty());
                    pieces = own;
                    theirs
                };
                // Upright, turned about z; tilted with its work plane, its own axes. Its pieces are in its family's axes, so it
                // is placed where their zero is ([`Model::component_placement`]): its insertion point less its family's origin.
                let placement = m.component_placement(cp);
                let zero: [f64; 3] = std::array::from_fn(|i| placement.origin[i] - placement.insertion[i]);
                let xyz = (cp.at.0 + zero[0], cp.at.1 + zero[1], cp.offset + zero[2]);
                let at = if placement.upright {
                    w.place(Some(storey), xyz, Some(heading(cp.angle)))
                } else {
                    w.place_tilted(storey, xyz, placement.axes[2], placement.axes[0])
                };
                let mut items = Vec::new();
                let mut made_of: Vec<u64> = Vec::new();
                for piece in &pieces {
                    let set = w.faceset(&piece.tris);
                    if !piece.material.trim().is_empty() {
                        let (material, style) = w.material_style(m, piece.material.trim());
                        if let Some(style) = style {
                            w.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                        }
                        if !made_of.contains(&material) {
                            made_of.push(material);
                        }
                    }
                    items.push(set);
                }
                // An assembly can have all its geometry on its shared products. Its own representation is optional.
                let shape = if items.is_empty() { "$".to_string() } else { format!("#{}", w.tessellated(&items)) };
                // A door's or a window's family is placed in a wall, never as a component.
                let (entity, kind, object_type) = f.ifc();
                let label = format!("{}:{}", cp.family, cp.type_name);
                let name = s(&label);
                let object = object_type.map_or_else(|| name.clone(), |o| s(&o));
                // What follows its tag, as IFC4 has its class: its predefined type, and what comes round it.
                let class = classes::class(&entity);
                let tail = class.map_or_else(|| format!(",{kind}"), |c| classes::fill(c.1, &kind));
                let ent = w.add(format!("{entity}({},$,{name},$,{object},#{at},{shape},'{id}'{tail})", w.guid(ELEMENT, id)));
                contained.entry(cp.level).or_default().push(ent);
                // Also in the room its family's room calculation point (else its insertion point) is in.
                if let Some(room) = rooms.component(cp) {
                    in_rooms.entry(room).or_default().push(ent);
                }
                let tools: Vec<_> = if theirs.is_empty() {
                    if !cp.void_cuts.is_empty() {
                        placed.insert(id, (ent, at));
                    }
                    Vec::new()
                } else {
                    m.explicit_voids(&cp.void_cuts, true)
                        .map(|(by, voids)| {
                            let local = voids.into_iter().map(|v| v.into_iter().map(|t| t.map(|p| placement.local(p))).collect()).collect();
                            (by, local)
                        })
                        .collect()
                };
                let mut meter = crate::csg::Meter::default();
                w.aggregate_openings((id, ent, at), pieces.iter(), &tools, &mut meter);
                products.insert(id, ent);
                let mut written: BTreeMap<&[Guid], Id> = BTreeMap::new();
                let host_values = (!shared.is_empty()).then(|| f.values(&cp.type_name, &cp.params).ok()).flatten();
                for (nid, path) in &shared {
                    let own: Vec<&Piece> = theirs.iter().filter(|p| p.nested == *path).collect();
                    let Some(Element::Nested(n)) = m.elements.get(*nid) else { continue };
                    // A shared assembly can have all its geometry on deeper shared instances. Keep the assembly
                    // in the aggregation chain, with its own type and bound values, just as for the root component.
                    if own.is_empty() && !theirs.iter().any(|p| p.nested.starts_with(path)) {
                        continue;
                    }
                    let position = w.place(Some(at), (0.0, 0.0, 0.0), None);
                    let selected = host_values.as_ref().and_then(|v| f.nested_values(path, v));
                    let family = selected.as_ref().map(|(family, _)| *family);
                    let part = w.nested_part(m, *nid, n, &own, position, family);
                    if let Some(family) = family {
                        let variant = embedded_types.variant(family, m.families.get(&n.family));
                        w.family_type(family, &n.family, &n.type_name, part, true, variant);
                    }
                    w.nested_properties(part, *nid, n, selected.as_ref().map(|(family, values)| (*family, values)));
                    w.aggregate_openings((*nid, part, position), own.into_iter(), &tools, &mut meter);
                    products.insert(*nid, part);
                    written.insert(path, *nid);
                }
                // Each a part of the shared instance it is nested in, the nearest written, else of its host: one
                // aggregation for each level (a knob of a handle of a cabinet).
                for (path, nid) in &written {
                    let whole = (1..path.len()).rev().find_map(|k| written.get(&path[..k]).copied()).unwrap_or(id);
                    if let Some(part) = products.get(nid) {
                        nested_parts.entry(whole).or_default().push(*part);
                    }
                }
                w.family_type(f, &cp.family, &cp.type_name, ent, false, None);
                w.hvac_component(ent, id, f, m.component_values(f, cp).ok().as_ref());
                // What it's made of: its material, or the set of them.
                let relating = match made_of.as_slice() {
                    [] => None,
                    [one] => Some(*one),
                    many => Some(w.made_of(&name, many)),
                };
                if let Some(r) = relating {
                    w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{r})", w.guid(COMPONENT_MATERIALS, id)));
                }
                // A board's own data: in a property set of BIMCraft's, and its system an IfcDistributionSystem it is assigned to.
                if let Some(panel) = &cp.panel {
                    let mut props = Vec::new();
                    if let Some(amps) = panel.mains {
                        props.push(w.add(format!("IFCPROPERTYSINGLEVALUE('Mains',$,IFCELECTRICCURRENTMEASURE({}),$)", real(amps))));
                    }
                    if let Some(n) = panel.slots {
                        props.push(w.add(format!("IFCPROPERTYSINGLEVALUE('Slots',$,IFCINTEGER({n}),$)")));
                    }
                    if let Some(name) = &panel.distribution {
                        props.push(w.text_property("DistributionSystem", None, name));
                        distribution.entry(name).or_default().push(ent);
                    }
                    if let Some(up) = panel.supply_from {
                        props.push(w.text_property(
                            "SupplyFrom",
                            Some("The GlobalId of the board that supplies this one"),
                            &compress(up.as_u128()),
                        ));
                    }
                    if !props.is_empty() {
                        w.define(ent, PANEL, &props, (PANEL_PROPERTIES, PANEL_DEFINES), id);
                    }
                }
                // A plant's parameters, each that has a value: a text as it reads, a list its items joined, a range its two ends.
                if let Some(params) = crate::plants::params::parameters(m, f, &cp.type_name) {
                    let props = w.plant_properties(&params);
                    if !props.is_empty() {
                        w.define(ent, PLANTING, &props, (PLANT_PROPERTIES, PLANT_DEFINES), id);
                    }
                }
            }
            // A creeper: a geographic element whose body is its leaves, an open surface, with its plant's parameters.
            Element::Creeper(x) => {
                let Some(&(_, storey)) = storeys.get(&x.level) else { continue };
                let base = m.elevation(x.level);
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let tris: Vec<[P3; 3]> =
                    crate::site::creeper::mesh(m, id, false).0.into_iter().map(|t| t.map(|p| [p[0], p[1], p[2] - base])).collect();
                let item = w.surface(&tris);
                let kind = if w.schema == Schema::Ifc2x3 { "'SurfaceModel'" } else { "'Tessellation'" };
                let made = crate::site::creeper::tones(m, x).1.map(|name| w.material_style(m, name));
                if let Some((_, Some(style))) = made {
                    w.add(format!("IFCSTYLEDITEM(#{item},(#{style}),$)"));
                }
                let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{kind},(#{item}))", w.body));
                let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
                let Some(t) = x.kind(m) else { continue };
                let ent = w.add(format!(
                    "IFCGEOGRAPHICELEMENT({},$,{},$,'Creeper',#{at},#{shape},'{id}',.USERDEFINED.)",
                    w.guid(ELEMENT, id),
                    s(if x.name.is_empty() { &x.type_name } else { &x.name }),
                ));
                contained.entry(x.level).or_default().push(ent);
                products.insert(id, ent);
                if let Some((material, _)) = made {
                    let guid = w.guid(PLANTS_MATERIALS, id);
                    w.add(format!("IFCRELASSOCIATESMATERIAL({guid},$,$,$,(#{ent}),#{material})"));
                }
                let props = [
                    w.typed_property("LeafCount", "IFCINTEGER", &x.count(m).to_string()),
                    w.typed_property("LeavesPerSquareMetre", "IFCREAL", &real(t.density)),
                    w.typed_property("AreaInSquareMetres", "IFCREAL", &real(x.area() / 1e6)),
                ];
                w.define(ent, CREEPER, &props, (AREA_PROPERTIES, AREA_DEFINES), id);
                let params = m.families.get(&t.family).and_then(|f| crate::plants::params::parameters(m, f, &t.type_name));
                let props = w.plant_properties(&params.unwrap_or_default());
                if !props.is_empty() {
                    w.define(ent, PLANTING, &props, (PLANT_PROPERTIES, PLANT_DEFINES), id);
                }
            }
            // A planting area or a hedge: a geographic element that is made of its plants, each one too, with a GlobalId of its own that is
            // the same in every export. The shape of a type at an age is written once and each plant's is that, placed.
            Element::PlantingArea(_) | Element::Hedge(_) => {
                let Some(a) = crate::site::planting::Bed::of(e) else { continue };
                let kind = if matches!(e, Element::Hedge(_)) { ("Hedge", "Hedge") } else { ("PlantingArea", "Planting Area") };
                let Some(&(_, storey)) = storeys.get(&a.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let own = m.guid(id);
                let whole = w.add(format!(
                    "IFCGEOGRAPHICELEMENT({},$,{},$,'{}',#{at},$,'{id}',.USERDEFINED.)",
                    w.guid(ELEMENT, id),
                    s(if a.name.is_empty() { kind.1 } else { &a.name }),
                    kind.0
                ));
                contained.entry(a.level).or_default().push(whole);
                products.insert(id, whole);
                let kinds: Vec<Option<MappedPlant>> = a.mix.iter().map(|share| w.mapped_plant(m, a.level, share)).collect();
                let mut standing: Vec<Vec<u64>> = vec![Vec::new(); a.mix.len()];
                for (i, (c, place)) in crate::site::planting::plants(m, &a).iter().zip(a.places.iter()).enumerate() {
                    let (Some(Some(kind)), Some(f)) = (kinds.get(place.of), m.families.get(&c.family)) else { continue };
                    let p = m.component_placement(c);
                    let zero: [f64; 3] = std::array::from_fn(|k| p.origin[k] - p.insertion[k]);
                    let put = w.place(Some(at), (c.at.0 + zero[0], c.at.1 + zero[1], c.offset + zero[2]), Some(heading(c.angle)));
                    let shape = w.mapped(kind.map);
                    let (entity, predefined, object) = f.ifc();
                    let tail = classes::class(&entity).map_or_else(|| format!(",{predefined}"), |k| classes::fill(k.1, &predefined));
                    let label = format!("{}:{}", c.family, c.type_name);
                    let ent = w.add(format!(
                        "{entity}({},$,{},$,{},#{put},#{shape},'{id}.{}'{tail})",
                        s(&compress(crate::site::planting::seed_of(own, i).as_u128())),
                        s(&label),
                        s(object.as_deref().unwrap_or(&label)),
                        i + 1
                    ));
                    w.family_type(f, &c.family, &c.type_name, ent, false, None);
                    if let Some(of) = standing.get_mut(place.of) {
                        of.push(ent);
                    }
                }
                let parts: Vec<u64> = standing.iter().flatten().copied().collect();
                if !parts.is_empty() {
                    w.add(format!("IFCRELAGGREGATES({},$,$,$,#{whole},({}))", w.guid(PARTS, id), refs(&parts)));
                }
                // What is said of a plant is said once of all of its share: its material and its plant's parameters.
                for (i, ((share, kind), of)) in a.mix.iter().zip(&kinds).zip(&standing).enumerate() {
                    let (Some(kind), false) = (kind, of.is_empty()) else { continue };
                    let key = w.part(id, i);
                    if let Some(material) = kind.material {
                        let guid = w.guid(PLANTS_MATERIALS, key);
                        w.add(format!("IFCRELASSOCIATESMATERIAL({guid},$,$,$,({}),#{material})", refs(of)));
                    }
                    let params = m.families.get(&share.family).and_then(|f| crate::plants::params::parameters(m, f, &share.type_name));
                    let props = w.plant_properties(&params.unwrap_or_default());
                    if !props.is_empty() {
                        let set = w.property_set(PLANTING, &props, PLANTS_PROPERTIES, key);
                        let guid = w.guid(PLANTS_DEFINES, key);
                        w.add(format!("IFCRELDEFINESBYPROPERTIES({guid},$,$,$,({}),#{set})", refs(of)));
                    }
                }
                let mut props = vec![w.typed_property("PlantCount", "IFCINTEGER", &parts.len().to_string())];
                let set = match e {
                    Element::Hedge(h) => {
                        props.push(w.typed_property("Rows", "IFCINTEGER", &h.rows.to_string()));
                        props.push(w.typed_property("SpacingInMetres", "IFCREAL", &real(h.spacing / 1000.0)));
                        props.push(w.typed_property("LengthInMetres", "IFCREAL", &real(crate::site::hedge::length(h) / 1000.0)));
                        HEDGE
                    }
                    Element::PlantingArea(a) => {
                        props.push(w.typed_property("PlantsPerSquareMetre", "IFCREAL", &real(a.density)));
                        props.push(w.typed_property("AreaInSquareMetres", "IFCREAL", &real(crate::geom::area(&a.boundary).abs() / 1e6)));
                        PLANTING_AREA
                    }
                    _ => continue,
                };
                w.define(whole, set, &props, (AREA_PROPERTIES, AREA_DEFINES), id);
            }
            Element::Stair(st) => {
                let Some(&(_, storey)) = storeys.get(&st.level) else { continue };
                let (base, l) = (m.elevation(st.level), stairs::stair(m, st));
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let ent = w.add(format!("IFCSTAIR({},$,'Stair',$,$,#{at},$,'{id}',{})", w.guid(ELEMENT, id), stair_shape(st)));
                contained.entry(st.level).or_default().push(ent);
                products.insert(id, ent);
                let (risers, riser, _) = m.flight(st);
                let kind = m.types.stair.get(&st.type_name);
                let nosing = kind.map_or(0.0, stairs::reach);
                let waist = kind.map_or(0.0, |t| t.slab());
                let held = crate::codes::limits(m, st).rules;
                let treads = if st.spiral.is_some() {
                    "SPIRAL"
                } else if st.path.iter().any(|s| s.arc != 0.0) {
                    "CURVED"
                } else {
                    "WINDER"
                };
                let mut parts = Vec::new();
                let mut flights = Vec::new();
                let made = stairs::solids(m, st);
                // Its nosings, its coves and its pans' fill of a material of their own are parts of their own, below.
                let trim = |s: &stairs::Solid| match s.role {
                    stairs::Role::Nosing => kind.map(|t| &t.nosing_material).filter(|n| !n.is_empty()),
                    stairs::Role::Cove => kind.map(|t| &t.cove_material).filter(|n| !n.is_empty()),
                    stairs::Role::Fill => kind.map(|t| &t.fill_material).filter(|n| !n.is_empty()),
                    stairs::Role::Strip => kind.map(|t| &t.strip_material).filter(|n| !n.is_empty()),
                    stairs::Role::Body => None,
                };
                let (trims, rest): (Vec<_>, Vec<_>) = made.iter().flatten().partition(|s| trim(s).is_some());
                let (finishes, structure): (Vec<_>, Vec<_>) = rest.into_iter().partition(|s| s.kind == stairs::PartKind::Finishes);
                match made.is_some().then_some(structure) {
                    // Built as its type builds it: each solid in the flight, the landing or the stringers it is part of.
                    Some(solids) => {
                        use stairs::PartKind as K;
                        let inside = |ring: &[P2], q: P2| geom::contains(ring, q);
                        let mut of_run: Vec<Vec<u64>> = vec![Vec::new(); l.runs.len()];
                        let mut of_pad: Vec<Vec<u64>> = vec![Vec::new(); l.pads.len()];
                        let mut members = Vec::new();
                        // One shape can't mix solids and face sets: with any mesh among them, all are face sets.
                        let meshed = solids.iter().any(|s| matches!(s.shape, stairs::Shape::Mesh { .. }));
                        let bodies: Vec<(K, P2, f64, u64)> = solids
                            .iter()
                            .map(|s| {
                                let (ring, _, high) = s.shape.plain();
                                let c = geom::centroid(ring);
                                (s.kind, c, high.at(c), w.stair_body(&s.shape, meshed, base))
                            })
                            .collect();
                        let solid = |w: &mut Step, bodies: &[u64]| if meshed { w.tessellated(bodies) } else { w.solid(bodies, &[]) };
                        for (k, c, top, brep) in &bodies {
                            let (c, top, brep) = (*c, *top, *brep);
                            if *k == K::Supports {
                                members.push(brep);
                                continue;
                            }
                            // Its flight: the run it lies over (a nosing reaches a little past it, and its last riser stands
                            // behind its end), of those over each other the one that climbs there; else the landing or tread under it.
                            let over = |r: &&stairs::Run| {
                                let along = (c - r.start).dot(r.u);
                                let across = (c - r.start).dot(r.u.perp()).abs();
                                let past = if *k == K::Risers { r.going() * 0.5 } else { 1.0 };
                                (-r.going() * 0.5..=r.length + past).contains(&along) && across <= r.width / 2.0 + 1.0 && *k != K::Landings
                            };
                            let run = l
                                .runs
                                .iter()
                                .position(|r| over(&r) && top > r.z.0 && top <= r.z.1 + 1.0)
                                .or_else(|| l.runs.iter().position(|r| over(&r)));
                            // A landing's nosing is just outside it: the nearest landing's.
                            let beside = || {
                                let far = |p: &stairs::Pad| {
                                    geom::ring_edges(&p.ring).map(|(a, b)| geom::dist_to_segment(c, a, b)).fold(f64::MAX, f64::min)
                                };
                                let landings = l.pads.iter().enumerate().filter(|(_, p)| !p.tread && *k == K::Landings);
                                landings.min_by(|(_, a), (_, b)| far(a).total_cmp(&far(b))).map(|(i, _)| i)
                            };
                            let pad = l.pads.iter().position(|p| inside(&p.ring, c)).or_else(beside);
                            match (run, pad) {
                                (Some(i), _) => of_run.get_mut(i).map(|v| v.push(brep)),
                                (None, Some(j)) => of_pad.get_mut(j).map(|v| v.push(brep)),
                                (None, None) => of_run.first_mut().or(of_pad.first_mut()).map(|v| v.push(brep)),
                            };
                        }
                        for (i, (run, breps)) in l.runs.iter().zip(of_run).enumerate() {
                            if breps.is_empty() {
                                continue;
                            }
                            let each = if run.risers > 0 { (run.z.1 - run.z.0) / f64::from(run.risers) } else { 0.0 };
                            let going = if run.risers > 1 { run.going() } else { st.tread };
                            let shape = solid(&mut w, &breps);
                            let fat = w.place(Some(at), (0.0, 0.0, 0.0), None);
                            let f = w.add(format!(
                                "IFCSTAIRFLIGHT({},$,{},$,$,#{fat},#{shape},$,{},{},{},{},.STRAIGHT.)",
                                w.guid(FLIGHT, w.part(id, i)),
                                s(&format!("Flight {}", i + 1)),
                                run.risers,
                                run.risers.saturating_sub(1),
                                real(each),
                                real(going)
                            ));
                            flights.push((f, run.risers, each, going, run.length, w.part(id, i)));
                            parts.push(f);
                        }
                        for (j, (pad, breps)) in l.pads.iter().zip(of_pad).enumerate() {
                            if breps.is_empty() {
                                continue;
                            }
                            let shape = solid(&mut w, &breps);
                            let pat = w.place(Some(at), (0.0, 0.0, 0.0), None);
                            parts.push(if pad.tread {
                                let guid = w.guid(FLIGHT, w.part(id, 10_000 + j));
                                w.add(format!("IFCSTAIRFLIGHT({guid},$,'Tread',$,$,#{pat},#{shape},$,1,1,{},$,.{treads}.)", real(riser)))
                            } else {
                                w.add(format!("IFCSLAB({},$,'Landing',$,$,#{pat},#{shape},$,.LANDING.)", w.guid(LANDING, w.part(id, j))))
                            });
                        }
                        if !members.is_empty() {
                            let shape = solid(&mut w, &members);
                            let mat = w.place(Some(at), (0.0, 0.0, 0.0), None);
                            parts.push(
                                w.add(format!("IFCMEMBER({},$,'Stringer',$,$,#{mat},#{shape},$,.STRINGER.)", w.guid(STAIR_MEMBERS, id))),
                            );
                        }
                    }
                    // A stair of no type: each tread a block from the stair's foot (or where it goes on to below it) up to it, as in 3D; its landings.
                    None => {
                        let foot = m.stair_span(st).0 - st.extend_below;
                        for (i, run) in l.runs.iter().enumerate() {
                            let each = if run.risers > 0 { (run.z.1 - run.z.0) / f64::from(run.risers) } else { 0.0 };
                            let fat = w.place(Some(at), (run.start.0, run.start.1, run.z.0 - base), Some(run.u));
                            let steps: Vec<(u64, f64, f64)> = (1..run.risers)
                                .map(|k| {
                                    let k = f64::from(k);
                                    (
                                        w.rectangle(P2((k - 0.5) * run.going(), 0.0), P2(run.going(), run.width)),
                                        foot - run.z.0,
                                        run.z.0 - foot + k * each,
                                    )
                                })
                                .collect();
                            let shape = w.bodies(&steps, &[], None);
                            let going = if run.risers > 1 { run.going() } else { st.tread };
                            let f = w.add(format!(
                                "IFCSTAIRFLIGHT({},$,{},$,$,#{fat},#{shape},$,{},{},{},{},.STRAIGHT.)",
                                w.guid(FLIGHT, w.part(id, i)),
                                s(&format!("Flight {}", i + 1)),
                                run.risers,
                                run.risers.saturating_sub(1),
                                real(each),
                                real(going)
                            ));
                            flights.push((f, run.risers, each, going, run.length, w.part(id, i)));
                            parts.push(f);
                        }
                        parts.extend(w.landings(&l, at, (base, base - foot), id, treads));
                    }
                }
                // The finishes its type lays over its treads, risers and landings: a covering, one of its parts.
                if !finishes.is_empty() {
                    let meshed = finishes.iter().any(|s| matches!(s.shape, stairs::Shape::Mesh { .. }));
                    let bodies: Vec<u64> = finishes.iter().map(|s| w.stair_body(&s.shape, meshed, base)).collect();
                    let shape = if meshed { w.tessellated(&bodies) } else { w.solid(&bodies, &[]) };
                    let cat = w.place(Some(at), (0.0, 0.0, 0.0), None);
                    parts.push(
                        w.add(format!("IFCCOVERING({},$,'Stair Finish',$,$,#{cat},#{shape},$,.FLOORING.)", w.guid(STAIR_COVERS, id))),
                    );
                }
                let own = [
                    (stairs::Role::Nosing, "Stair Nosing", "MOLDING"),
                    (stairs::Role::Cove, "Stair Cove", "MOLDING"),
                    (stairs::Role::Fill, "Stair Pan Fill", "FLOORING"),
                    (stairs::Role::Strip, "Stair Nosing Strip", "MOLDING"),
                ];
                for (k, (role, name, class)) in own.into_iter().enumerate() {
                    let of: Vec<&stairs::Solid> = trims.iter().copied().filter(|s| s.role == role).collect();
                    let Some(material) = of.first().and_then(|s| trim(s)) else { continue };
                    let bodies: Vec<u64> = of.iter().map(|s| w.stair_body(&s.shape, true, base)).collect();
                    let shape = w.tessellated(&bodies);
                    let place = w.place(Some(at), (0.0, 0.0, 0.0), None);
                    let part = w.part(id, k);
                    let covering = w.add(format!("IFCCOVERING({},$,'{name}',$,$,#{place},#{shape},$,.{class}.)", w.guid(STAIR_TRIM, part)));
                    parts.push(covering);
                    let material = w.material(m, material);
                    w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{covering}),#{material})", w.guid(STAIR_TRIM_MATERIALS, part)));
                }
                // What every IFC reader looks for on a stair (Pset_StairCommon) and on each flight (Pset_StairFlightCommon),
                // and its flights' lengths.
                let len = |w: &mut Step, n: &str, v: f64| w.typed_property(n, "IFCPOSITIVELENGTHMEASURE", &real(v.max(0.001)));
                let count = |w: &mut Step, n: &str, v: u32| w.typed_property(n, "IFCCOUNTMEASURE", &v.to_string());
                let walk = match held.walk_line {
                    crate::codes::WalkLine::Centre => st.width / 2.0,
                    crate::codes::WalkLine::NarrowSide => held.walk_line_offset.min(st.width),
                };
                let mut common = vec![
                    count(&mut w, "NumberOfRiser", risers),
                    count(&mut w, "NumberOfTreads", risers.saturating_sub(1)),
                    len(&mut w, "RiserHeight", riser),
                    len(&mut w, "TreadLength", st.tread),
                    w.typed_property("NosingLength", "IFCLENGTHMEASURE", &real(nosing)),
                    len(&mut w, "WalkingLineOffset", walk),
                    len(&mut w, "RequiredHeadroom", held.headroom),
                    w.typed_property("IsExternal", "IFCBOOLEAN", ".F."),
                ];
                if waist > 0.0 {
                    common.push(len(&mut w, "WaistThickness", waist));
                }
                if !st.type_name.is_empty() {
                    common.push(w.add(format!("IFCPROPERTYSINGLEVALUE('Reference',$,IFCIDENTIFIER({}),$)", s(&st.type_name))));
                }
                // Written once with the rest of its `Pset_StairCommon` (its phase's `Status`), as every element's common set is.
                w.common.entry(id).or_insert((ent, "Pset_StairCommon", Vec::new())).2.extend(common);
                for (f, n, each, going, length, key) in flights {
                    let mut props = vec![
                        count(&mut w, "NumberOfRiser", n),
                        count(&mut w, "NumberOfTreads", n.saturating_sub(1)),
                        len(&mut w, "RiserHeight", each),
                        len(&mut w, "TreadLength", going),
                        w.typed_property("NosingLength", "IFCLENGTHMEASURE", &real(nosing)),
                        len(&mut w, "WalkingLineOffset", walk),
                        len(&mut w, "Headroom", held.headroom),
                    ];
                    if waist > 0.0 {
                        props.push(len(&mut w, "WaistThickness", waist));
                    }
                    w.define(f, "Pset_StairFlightCommon", &props, (FLIGHT_PSET, FLIGHT_PSET_DEFINES), key);
                    w.quantities(f, "Qto_StairFlightBaseQuantities", &[("Length", "LENGTH", length)], key);
                }
                // Its own: the stair as BIMCraft holds it and its type, for an import to make it again.
                let mut own = serde_json::to_value(st).unwrap_or_default();
                if let Some(o) = own.as_object_mut() {
                    o.remove("level");
                    o.remove("top_level");
                }
                let mut props = vec![
                    w.text_property("Definition", Some("The stair as BIMCraft holds it, as JSON"), &own.to_string()),
                    w.typed_property("Level Elevation", "IFCLENGTHMEASURE", &real(base)),
                ];
                if let Some(top) = st.top_level {
                    props.push(w.typed_property("Top Level Elevation", "IFCLENGTHMEASURE", &real(m.elevation(top))));
                }
                if let Some(t) = kind {
                    props.push(w.text_property(
                        "Type",
                        Some("Its stair type as BIMCraft holds it, as JSON"),
                        &serde_json::to_string(t).unwrap_or_default(),
                    ));
                }
                w.define(ent, STAIR, &props, (STAIR_OWN, STAIR_OWN_DEFINES), id);
                // Its structure's material.
                if let Some(name) = kind.map(|t| t.material.clone()).filter(|n| !n.is_empty()) {
                    let mat = w.material(m, &name);
                    w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{mat})", w.guid(STAIR_MATERIALS, id)));
                }
                wholes.insert(id, (ent, at, base, parts));
            }
            Element::Ramp(r) => {
                let Some(&(_, storey)) = storeys.get(&r.level) else { continue };
                let (base, l) = (m.elevation(r.level), stairs::ramp(m, r));
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let ent = w.add(format!("IFCRAMP({},$,'Ramp',$,$,#{at},$,'{id}',{})", w.guid(ELEMENT, id), shape_of(&r.landings, "RAMP")));
                contained.entry(r.level).or_default().push(ent);
                products.insert(id, ent);
                // Its flights, each solid from the floor up to its slope, as in 3D; its landings.
                let mut parts = Vec::new();
                for (i, run) in l.runs.iter().enumerate() {
                    let g = run.u * ((run.z.1 - run.z.0) / run.length.max(1e-9));
                    let top = walls::Plane { z: run.z.0 - g.dot(run.start), g };
                    let brep = w.prism(&run.ring(), &walls::Plane::flat(base), &top, base);
                    let shape = w.solid(&[brep], &[]);
                    let fat = w.place(Some(at), (0.0, 0.0, 0.0), None);
                    parts.push(
                        w.add(format!("IFCRAMPFLIGHT({},$,'Flight',$,$,#{fat},#{shape},$,.STRAIGHT.)", w.guid(FLIGHT, w.part(id, i)))),
                    );
                }
                parts.extend(w.landings(&l, at, (base, 0.0), id, "STRAIGHT"));
                wholes.insert(id, (ent, at, base, parts));
            }
            // On a stair or a ramp, it's one of its parts; see below.
            // A room separation line: a virtual element along its line, which bounds spaces and is nothing else.
            Element::RoomSeparator(rs) => {
                let Some(&(_, storey)) = storeys.get(&rs.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let (a, b) = (w.point(rs.start), w.point(rs.end));
                let line = w.add(format!("IFCPOLYLINE((#{a},#{b}))"));
                let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{axis},'Axis','Curve2D',(#{line}))"));
                let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
                // IFC4.3's says what it is: a boundary.
                let kind = if w.schema == Schema::Ifc4x3 { ",.BOUNDARY." } else { "" };
                let ent = w.add(format!(
                    "IFCVIRTUALELEMENT({},$,'Room Separation Line',$,'{SEPARATION}',#{at},#{shape},'{id}'{kind})",
                    w.guid(ELEMENT, id)
                ));
                contained.entry(rs.level).or_default().push(ent);
                products.insert(id, ent);
            }
            // A reinforcing bar: a disk swept along each straight piece of its path (a sweep round a sharp corner is no solid
            // IfcOpenShell builds), in the steel it is of.
            Element::Rebar(rb) => {
                let Some(&(_, storey)) = storeys.get(&rb.level) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                let shape = w.disks_along(&rb.path, rb.diameter / 2.0);
                let area = std::f64::consts::PI * rb.diameter * rb.diameter / 4.0;
                let length = crate::rebar::length(&rb.path);
                // Its surface is its steel's, as the project's structural code has it for the bar's anchorage. IFC tells a
                // plain bar from a textured one, which a ribbed and an indented one both are; a code with no bond rules
                // says neither.
                let surface = match crate::reinforce::bar_surface(m, &rb.grade).as_deref() {
                    Some("plain") => ".PLAIN.",
                    Some("ribbed" | "indented") => ".TEXTURED.",
                    _ => "$",
                };
                let ent = w.add(format!(
                    "IFCREINFORCINGBAR({},$,{},$,$,#{at},#{shape},'{id}',{},{},{},{},.NOTDEFINED.,{surface})",
                    w.guid(ELEMENT, id),
                    s(&format!("Bar {}", rb.diameter)),
                    s(&rb.grade),
                    real(rb.diameter),
                    // In the file's square metres, to twelve places: a bar's section is a ten-thousandth of one.
                    ratio(area / 1e6),
                    real(length)
                ));
                // What it measures: its length along its path and its weight, as its schedule and the steel list have them.
                let values = [("Length", "LENGTH", length), ("Weight", "WEIGHT", crate::rebar::weight_kg(rb.diameter, length))];
                w.quantities(ent, "Qto_ReinforcingElementBaseQuantities", &values, id);
                if !rb.grade.trim().is_empty() {
                    steels.entry(rb.grade.as_str()).or_default().push(ent);
                }
                bars.push((rb.level, rb.host.and_then(|h| m.elements.id(h)), ent));
                products.insert(id, ent);
            }
            Element::Railing(rl) if rl.host.is_none() => {
                let Some(&(_, storey)) = storeys.get(&rl.level) else { continue };
                let ent = w.railing(m, id, rl, storey, m.elevation(rl.level), axis);
                contained.entry(rl.level).or_default().push(ent);
                products.insert(id, ent);
            }
            Element::Roof(r) => {
                let (Some(&(_, storey)), pieces) = (storeys.get(&r.level), m.roof_slabs(r)) else { continue };
                let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
                // A shaped one is one closed faceted Brep, as a shaped floor is; any other a shell round each piece.
                let breps: Vec<u64> = match m.roof_solid(r) {
                    Some(solid) => vec![w.polyhedron(&solid, m.elevation(r.level))],
                    None => pieces.iter().map(|(face, rise)| w.brep(face, m.elevation(r.level), *rise)).collect(),
                };
                let shape = w.solid(&breps, &[]);
                // One slope, its other edges raising none, is a shed whatever its gables; two or more are a gable's or a hip's.
                let one = || m.roof_faces(r).is_ok_and(|faces| faces.len() == 1);
                let kind = match (&r.extrusion, r.slope == 0.0, r.gable || !r.gables.is_empty()) {
                    (Some(x), ..) => [".SHED_ROOF.", ".GABLE_ROOF."].get(x.profile.len().saturating_sub(2)).unwrap_or(&".FREEFORM."),
                    (None, true, _) => ".FLAT_ROOF.",
                    (None, false, _) if one() => ".SHED_ROOF.",
                    (None, false, true) => ".GABLE_ROOF.",
                    (None, false, false) => ".HIP_ROOF.",
                };
                let ent = w.add(format!(
                    "IFCROOF({},$,{},$,{},#{at},#{shape},'{id}',{kind})",
                    w.guid(ELEMENT, id),
                    s(&r.type_name),
                    s(&r.type_name)
                ));
                contained.entry(r.level).or_default().push(ent);
                products.insert(id, ent);
                // Its type is flat only where the roof is (the test its own kind takes above), else NOTDEFINED.
                let flat = r.extrusion.is_none() && r.slope == 0.0;
                w.typed("IFCROOFTYPE", if flat { ".FLAT_ROOF." } else { ".NOTDEFINED." }, &r.type_name, ent);
                // Its fascias, each a product of its own covering it.
                let swept = roof_fascias(m, id, r);
                if !swept.is_empty() {
                    let (standing, parts) = w.sweeps(m, id, ent, storey, m.elevation(r.level), swept);
                    contained.entry(r.level).or_default().extend(standing);
                    if !parts.is_empty() {
                        framed.push((id, parts));
                    }
                }
                hosts.insert(id, (ent, at, m.elevation(r.level)));
                // Framed, its members are its parts, each placed in its slope's frame in the roof's own placement (at the plan's
                // origin and axes), none in a placement of its own that would place no product (IFC2x3 holds each to one); it
                // keeps its own body, the whole roof. IFC2x3's IfcRoof may be decomposed only when it has no body of its own,
                // so there they stand in its storey instead.
                if m.roof_framing(r).is_some()
                    && let Ok(Some(framing)) = crate::framing::roof::roof(m, id)
                {
                    let members = w.members(m, id, &framing, at, m.elevation(r.level));
                    if w.schema == Schema::Ifc2x3 {
                        contained.entry(r.level).or_default().extend(members);
                    } else {
                        framed.push((id, members));
                    }
                }
                // Gross follows the actual planes with authored openings filled; courtyards and joins remain.
                // Net follows the same roof geometry used for export, less its openings and intersecting shafts.
                // A roof whose faces can't be found (a gable edge its footprint doesn't have) has no area to say: none is written.
                if let Some(q) = m.quantities(id) {
                    // ProjectedArea stays the gross plan of the schema: its openings are filled, as GrossArea fills them.
                    let mut gross_roof = r.clone();
                    gross_roof.openings.clear();
                    gross_roof.dormer_cuts.clear();
                    let projected: f64 = m.roof_faces(&gross_roof).map_or(0.0, |faces| {
                        faces
                            .iter()
                            .map(|(loops, _)| {
                                let Some((outer, holes)) = loops.split_first() else { return 0.0 };
                                geom::area(outer).abs() - holes.iter().map(|h| geom::area(h).abs()).sum::<f64>()
                            })
                            .sum()
                    });
                    let gross = q.areas.net + q.areas.openings;
                    let values = [
                        ("GrossArea", "AREA", gross / 1e6),
                        ("NetArea", "AREA", q.areas.net / 1e6),
                        ("ProjectedArea", "AREA", projected / 1e6),
                    ];
                    w.quantities(ent, "Qto_RoofBaseQuantities", &values, id);
                }
            }
            _ => {}
        }
    }
    // Railings along stairs and ramps join their parts; each stair and ramp is the sum of its parts.
    for (&id, e) in &m.elements {
        if let Element::Railing(rl) = e
            && let Some((_, at, base, _)) = rl.host.and_then(|h| wholes.get(&m.elements.id(h)?)).cloned()
        {
            let ent = w.railing(m, id, rl, at, base, axis);
            products.insert(id, ent);
            if let Some((_, _, _, parts)) = rl.host.and_then(|h| wholes.get_mut(&m.elements.id(h)?)) {
                parts.push(ent);
            }
        }
    }
    for (id, (ent, _, _, parts)) in &wholes {
        w.add(format!("IFCRELAGGREGATES({},$,$,$,#{ent},({}))", w.guid(PARTS, *id), refs(parts)));
    }
    // A bar is a part of the element it reinforces; one with none, or whose host isn't written, is in its level. A framed
    // wall's, floor's or roof's members are its parts with them.
    let mut reinforced: BTreeMap<Id, Vec<u64>> = BTreeMap::new();
    for (host, parts) in framed {
        reinforced.entry(host).or_default().extend(parts);
    }
    for (host, parts) in nested_parts {
        reinforced.entry(host).or_default().extend(parts);
    }
    // A materialized framing member is part of what it frames, where that host is written.
    for (id, e) in &m.elements {
        let Element::FramingMember(mb) = e else { continue };
        let (Some(host), Some(&ent)) = (mb.host.and_then(|h| m.elements.id(h)), products.get(id)) else { continue };
        if products.contains_key(&host) {
            reinforced.entry(host).or_default().push(ent);
        }
    }
    for (level, host, ent) in bars {
        match host.filter(|h| products.contains_key(h)) {
            Some(h) => reinforced.entry(h).or_default().push(ent),
            None => contained.entry(level).or_default().push(ent),
        }
    }
    // The bars of a steel are of a material of its name. IFC4 has a bar's `SteelGrade` deprecated for a material association,
    // which it expects at the bar's type; no bar type is written, so it is the bars' own.
    for (grade, ents) in &steels {
        let material = w.material(m, grade);
        let key = grade.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
        w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{material})", w.guid(REBAR_MATERIALS, mix(key)), refs(ents)));
    }
    for (host, parts) in &reinforced {
        if let Some(ent) = products.get(host) {
            w.add(format!("IFCRELAGGREGATES({},$,$,$,#{ent},({}))", w.guid(PARTS, *host), refs(parts)));
        }
    }
    // A shaft voids each floor, ceiling and roof it passes through: an opening in each, its
    // outline swept up the shaft's whole height.
    for (&host, &(ent, at, z)) in &hosts {
        let slabs = match m.elements.get(host) {
            Some(Element::Floor(f)) => m.floor_slabs(f),
            Some(Element::Ceiling(c)) => m.ceiling_slabs(c),
            Some(Element::Roof(r)) => m.roof_slabs(r),
            _ => Vec::new(),
        };
        let mut shafts: Vec<Id> = slabs.iter().flat_map(|(face, rise)| m.less_shafts(face, *rise).1).collect();
        shafts.sort_unstable();
        shafts.dedup();
        for id in shafts {
            let Some(Element::Shaft(sh)) = m.elements.get(id) else { continue };
            let (bottom, top) = m.span(sh.level, sh.base_offset, sh.top_level, sh.height);
            let key = mix(id) ^ host;
            let o_at = w.place(Some(at), (0.0, 0.0, bottom - z), None);
            let profile = w.profile(&sh.boundary, &[]);
            let shape = w.body(profile, 0.0, top - bottom, &[]);
            let opening = w.add(format!("IFCOPENINGELEMENT({},$,'Shaft',$,$,#{o_at},#{shape},'{id}',.OPENING.)", w.guid(SHAFT, key)));
            w.add(format!("IFCRELVOIDSELEMENT({},$,$,$,#{ent},#{opening})", w.guid(SHAFT_VOIDS, key)));
        }
    }
    // What is on a face of a floor, a ceiling, a roof or a wall cuts it with its own voids where they reach it (T16b): an
    // opening for each such component, its body those voids as closed face sets, in its host's frame.
    for (&host, e) in &m.elements {
        let frame: Box<dyn Fn(P3) -> P3> = match e {
            Element::Floor(_) | Element::Ceiling(_) | Element::Roof(_) if hosts.contains_key(&host) => {
                let z = hosts.get(&host).map_or(0.0, |h| h.2);
                Box::new(move |p: P3| [p[0], p[1], p[2] - z])
            }
            Element::Wall(wl) if placed.contains_key(&host) => {
                let (start, u, base) = (wl.start, Axis::of(wl).tangent(0.0), m.own_base(wl));
                Box::new(move |p: P3| {
                    let d = P2(p[0], p[1]) - start;
                    [d.dot(u), d.dot(u.perp()), p[2] - base]
                })
            }
            Element::Component(cp) if placed.contains_key(&host) => {
                let placement = m.component_placement(cp);
                Box::new(move |p| placement.local(p))
            }
            _ => continue,
        };
        let Some((ent, at)) = hosts.get(&host).map(|h| (h.0, h.1)).or_else(|| placed.get(&host).copied()) else { continue };
        for (by, voids) in crate::view3d::reaching_voids(m, host) {
            let items: Vec<u64> = voids.iter().map(|v| w.faceset(&v.iter().map(|t| t.map(&frame)).collect::<Vec<_>>())).collect();
            let explicit = !matches!(e, Element::Wall(_)) && e.void_cuts().is_some_and(|cuts| cuts.contains(&m.guid(by)));
            w.project_opening((host, ent, at), by, &items, explicit);
        }
        // A wall's reveals, each a recess in it, by its own GUID.
        let Element::Wall(wl) = e else { continue };
        for (i, tris) in walls::sweeps::reveals::cutters(m, host, None) {
            let Some(r) = wl.reveals.get(i) else { continue };
            let item = w.faceset(&tris.iter().map(|t| t.map(&frame)).collect::<Vec<_>>());
            w.recess((ent, at), r, item);
        }
    }
    for (&id, e) in &m.elements {
        let (Element::Door(o) | Element::Window(o)) = e else { continue };
        let (Some(t), Some(wl), Some(&(wall, wall_at))) =
            (m.opening_type(e), m.wall(o.host), m.elements.id(o.host).and_then(|h| placed.get(&h)))
        else {
            continue;
        };
        // From its jamb toward the wall's start, square to the wall at its middle, in the wall's frame.
        // Its opening's middle and bottom are its family's datums' (`Model::opening_middle`), its forms drawn about them; across
        // the wall they stand off its middle as its family's origin says.
        let axis = Axis::of(wl);
        let ((middle, sill), across) = (m.opening_middle(o), -m.opening_origin(o)[1] + 0.0);
        let (u, way) = (axis.tangent(0.0), axis.tangent(middle));
        let jamb = axis.at(middle, walls::centre(m, wl)) - way * (t.width / 2.0) - wl.start;
        let at = w.place(Some(wall_at), (jamb.dot(u), jamb.dot(u.perp()), sill), Some(P2(way.dot(u), way.dot(u.perp()))));
        // The hole reaches 10 mm past both faces so it cuts cleanly; through a curved wall, past its bow too.
        let bow = axis.radius().map_or(0.0, |r| {
            let inner = r - m.thickness(wl) / 2.0 - walls::centre(m, wl).abs();
            if inner > t.width / 2.0 { inner - (inner * inner - t.width * t.width / 4.0).sqrt() } else { t.width }
        });
        // Of a family whose voids cut the wall, those voids, closed face sets standing at the middle of the opening as its
        // forms do; else the rectangle of its width and height.
        // In a slanted wall they lean with it from its base, where `at` stands, so they cut it whichever way the opening stands.
        let rate = m.host_lean(o);
        let voids: Vec<Vec<[P3; 3]>> = m
            .opening_voids_local(e)
            .into_iter()
            .map(|v| v.iter().map(|t| t.map(|p| [p[0], p[1] + rate * (sill + p[2]), p[2]])).collect())
            .collect();
        // Through a slanted wall, as deep again as it leans over the opening's height, either way, so it cuts all of it.
        let lean = rate.abs() * (2.0 * (o.sill.abs() + t.height));
        let (thick, _) = walls::faces_at(m, wl, Some(m.own_base(wl)));
        let thick = (thick - walls::faces_at(m, wl, Some(m.own_base(wl))).1).max(m.thickness(wl));
        let (opening_at, shape) = if voids.is_empty() {
            let profile = w.rectangle(P2(t.width / 2.0, 0.0), P2(t.width, thick + 20.0 + 2.0 * bow + 2.0 * lean));
            (at, w.body(profile, 0.0, t.height, &[]))
        } else {
            let items: Vec<u64> = voids.iter().map(|v| w.faceset(v)).collect();
            let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','Tessellation',({}))", w.body, refs(&items)));
            (w.place(Some(at), (t.width / 2.0, across, 0.0), None), w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))")))
        };
        let opening = w.add(format!("IFCOPENINGELEMENT({},$,'Opening',$,$,#{opening_at},#{shape},$,.OPENING.)", w.guid(OPENING, id)));
        w.add(format!("IFCRELVOIDSELEMENT({},$,$,$,#{wall},#{opening})", w.guid(VOIDS, id)));
        // The door or window itself: a 50 mm panel centred in the wall; of a family, its forms as a component's are,
        // closed face sets in their materials' colours, standing at the middle of the opening.
        // In a slanted wall, across it where the wall has leant to: a slanted one at each height, a vertical one halfway up.
        let leaning = |p: P3| {
            let up = if o.slanted { p[2] } else { t.height / 2.0 };
            [p[0], p[1] + rate * (sill + up), p[2]]
        };
        let leant = |tris: &[[P3; 3]]| -> Vec<[P3; 3]> { tris.iter().map(|t| t.map(leaning)).collect() };
        let mut made_of: Vec<u64> = Vec::new();
        let (fill_at, shape) = match m.opening_local(e) {
            Some((pieces, _)) => {
                let mut items = Vec::new();
                for piece in &pieces {
                    let set = w.faceset(&leant(&piece.tris));
                    if !piece.material.trim().is_empty() {
                        let (material, style) = w.material_style(m, piece.material.trim());
                        if let Some(style) = style {
                            w.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                        }
                        if !made_of.contains(&material) {
                            made_of.push(material);
                        }
                    }
                    items.push(set);
                }
                let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body',{},({}))", w.body, w.meshed(), refs(&items)));
                (w.place(Some(at), (t.width / 2.0, across, 0.0), None), w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))")))
            }
            None if rate != 0.0 => {
                let ring =
                    |z: f64| [[0.0, -25.0], [t.width, -25.0], [t.width, 25.0], [0.0, 25.0]].map(|[x, y]| leaning([x, y, z])).to_vec();
                let set = w.faceset(&walls::slant::closed(ring(0.0), ring(t.height)));
                let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','Tessellation',(#{set}))", w.body));
                (w.place(Some(at), (0.0, 0.0, 0.0), None), w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))")))
            }
            None => {
                let profile = w.rectangle(P2(t.width / 2.0, 0.0), P2(t.width, 50.0));
                (w.place(Some(at), (0.0, 0.0, 0.0), None), w.body(profile, 0.0, t.height, &[]))
            }
        };
        let (h, wd) = (real(t.height), real(t.width));
        // Named `Family:Type` as Revit names them; a project's own type, by its name.
        let label = o.family.as_ref().map_or_else(|| o.type_name.clone(), |f| format!("{f}:{}", o.type_name));
        let name = s(&label);
        let user_operation = t.operation.and_then(Operation::ifc_door_user).map_or_else(|| "$".into(), s);
        // How it opens, as its family or its type says; a door that says nothing swings.
        let ent = if matches!(e, Element::Door(_)) {
            let operation = Operation::ifc_door(t.operation, o.flip_hand);
            w.add(format!(
                "IFCDOOR({},$,{name},$,{name},#{fill_at},#{shape},{},{h},{wd},.DOOR.,{operation},{user_operation})",
                w.guid(ELEMENT, id),
                s(&o.mark)
            ))
        } else {
            let partitioning = Operation::ifc_window_partitioning(t.operation);
            w.add(format!(
                "IFCWINDOW({},$,{name},$,{name},#{fill_at},#{shape},{},{h},{wd},.WINDOW.,{partitioning},$)",
                w.guid(ELEMENT, id),
                s(&o.mark)
            ))
        };
        // Its type object: after its PredefinedType, the operation (a door's) or partitioning (a window's) its type has, that
        // the occurrence's own sizes take precedence over the type's, and the custom operation where IFC has no enum.
        let (class, predefined, how) = if matches!(e, Element::Door(_)) {
            ("IFCDOORTYPE", ".DOOR.", Operation::ifc_door(t.operation, false))
        } else {
            ("IFCWINDOWTYPE", ".WINDOW.", Operation::ifc_window_partitioning(t.operation))
        };
        let user_operation = if matches!(e, Element::Door(_)) { user_operation } else { "$".into() };
        let after = format!(",{how},.T.,{user_operation}");
        let family = o.family.as_ref().map(|name| (name.clone(), None));
        w.build((class.into(), String::new(), after, label, None, family), predefined).occurrences.push(ent);
        w.add(format!("IFCRELFILLSELEMENT({},$,$,$,#{opening},#{ent})", w.guid(FILLS, id)));
        let qto = if matches!(e, Element::Door(_)) { "Qto_DoorBaseQuantities" } else { "Qto_WindowBaseQuantities" };
        let values = [
            ("Width", "LENGTH", t.width),
            ("Height", "LENGTH", t.height),
            ("Perimeter", "LENGTH", 2.0 * (t.width + t.height)),
            ("Area", "AREA", t.width * t.height / 1e6),
        ];
        w.quantities(ent, qto, &values, id);
        // What a family's door or window is made of: its material, or the set of them.
        let relating = match made_of.as_slice() {
            [] => None,
            [one] => Some(*one),
            many => Some(w.made_of(&s(&o.type_name), many)),
        };
        if let Some(r) = relating {
            w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{r})", w.guid(COMPONENT_MATERIALS, id)));
        }
        // In its own level's storey: an upper floor's door in a wall that runs past it is on that floor.
        contained.entry(m.opening_level(e).unwrap_or(wl.level)).or_default().push(ent);
        products.insert(id, ent);
    }
    // Compound types' layers: a layer set for each type used, each layer's material once, with its
    // colour for viewers to shade it in; for each wall type and line its walls stand on, the set's
    // use, from their exterior faces in.
    let layer_set = |w: &mut Step, name: &str, layers: &[Layer]| -> u64 {
        let mut ids = Vec::new();
        for l in layers {
            let material = match l.material.trim() {
                "" => "$".to_string(),
                named => format!("#{}", w.material(m, named)),
            };
            let category = match l.function {
                Function::Structure => "'LoadBearing'",
                Function::Thermal => "'Insulation'",
                Function::Finish => "'Finish'",
                Function::Substrate => "'Substrate'",
                Function::Membrane => "'Membrane'",
            };
            // The variable layer (MOD-16) says so in its description: IFC has no word of its own for a layer that tapers.
            let description = if l.variable { "'Variable'" } else { "$" };
            // Its priority, which IFC4 counts out of 100, where the project's elements cut each other by them.
            let priority = if m.material_priorities {
                (f64::from(crate::priority::of(m, &l.material)) * 100.0 / f64::from(crate::priority::MAX)).round().to_string()
            } else {
                "$".to_string()
            };
            ids.push(w.add(format!("IFCMATERIALLAYER({material},{},$,$,{description},{category},{priority})", real(l.thickness))));
        }
        w.add(format!("IFCMATERIALLAYERSET(({}),{},$)", refs(&ids), s(name)))
    };
    // A wall's set is its composition in force in the last phase (its type's, where it
    // has no snapshot): walls of one type whose finishes differ by phase group by the
    // composition they end with, as compound floors group below.
    type WallUses<'a> = BTreeMap<(&'a str, String, String), (Vec<Layer>, Vec<u64>)>;
    let mut wall_uses: WallUses<'_> = BTreeMap::new();
    for (id, (ent, _)) in &placed {
        let Some(wl) = m.wall(*id) else { continue };
        let layers = m.wall_layers_at(wl, None);
        if layers.is_empty() {
            continue;
        }
        let key = serde_json::to_string(&*layers).unwrap_or_default();
        wall_uses
            .entry((wl.type_name.as_str(), real(walls::faces(m, wl).0), key))
            .or_insert_with(|| (layers.to_vec(), Vec::new()))
            .1
            .push(*ent);
    }
    // A compound floor's set, from its top down, for each composition in force in the last phase (its type's, where it
    // has none) and how high its top is over its level; a roof's or a ceiling's set as it is.
    type SlabUses<'a> = BTreeMap<(&'a str, &'a str, String, String), (Vec<Layer>, Vec<u64>)>;
    let mut slab_uses: SlabUses<'_> = BTreeMap::new();
    for (&id, &(ent, ..)) in &hosts {
        let (cat, name, offset, layers) = match m.elements.get(id) {
            Some(Element::Floor(f)) => (
                "floor",
                f.type_name.as_str(),
                real(m.floor_top_at(f, None).at(f.boundary.first().copied().unwrap_or_default()) - m.elevation(f.level)),
                m.floor_layers_at(f, None),
            ),
            Some(Element::Roof(r)) => ("roof", r.type_name.as_str(), String::new(), Cow::Borrowed(m.type_layers("roof", &r.type_name))),
            Some(Element::Ceiling(c)) => ("ceiling", c.type_name.as_str(), String::new(), m.ceiling_layers_at(c, None)),
            Some(Element::Soffit(so)) => {
                ("soffit", so.type_name.as_str(), String::new(), Cow::Borrowed(m.type_layers("soffit", &so.type_name)))
            }
            _ => continue,
        };
        if !layers.is_empty() {
            let key = serde_json::to_string(&*layers).unwrap_or_default();
            slab_uses.entry((cat, name, offset, key)).or_insert_with(|| (layers.to_vec(), Vec::new())).1.push(ent);
        }
    }
    let mut slab_sets: BTreeMap<(&str, &str, String), u64> = BTreeMap::new();
    for (k, ((cat, name, offset, key), (layers, ents))) in slab_uses.into_iter().enumerate() {
        let set = match slab_sets.get(&(cat, name, key.clone())) {
            Some(set) => *set,
            None => {
                let set = layer_set(&mut w, name, &layers);
                slab_sets.insert((cat, name, key), set);
                set
            }
        };
        let relating = if cat == "floor" { w.add(format!("IFCMATERIALLAYERSETUSAGE(#{set},.AXIS3.,.NEGATIVE.,{offset},$)")) } else { set };
        w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{relating})", w.guid(SLAB_MATERIALS, k as u64), refs(&ents)));
    }
    let mut wall_sets: BTreeMap<(&str, String), u64> = BTreeMap::new();
    for (k, ((name, offset, key), (layers, ents))) in wall_uses.into_iter().enumerate() {
        let set = match wall_sets.get(&(name, key.clone())) {
            Some(set) => *set,
            None => {
                let set = layer_set(&mut w, name, &layers);
                wall_sets.insert((name, key), set);
                set
            }
        };
        let usage = w.add(format!("IFCMATERIALLAYERSETUSAGE(#{set},.AXIS2.,.NEGATIVE.,{offset},$)"));
        w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,({}),#{usage})", w.guid(MATERIALS, k as u64), refs(&ents)));
    }
    // The regions the rooms of the last phase cut a floor, a ceiling or a wall into, each
    // a part of its element with the layer set it stands with there: the element is one
    // product, its regions are its parts, aggregated to it.
    for (id, e) in &m.elements {
        // A floor or ceiling from the one division every reader has, so a part
        // here is the cell the drawing paints and the takeoff counts.
        let regions = match e {
            Element::Floor(_) | Element::Ceiling(_) => m
                .phases
                .last()
                .map(|phase| crate::room_outline::division(m, e, *id, phase))
                .filter(|regions| {
                    regions.iter().any(|region| region.layers.is_some())
                        || match e {
                            // The strip closing into a ceiling part is
                            // outside its outline: a part of it here even
                            // where no finish of its own was written, or
                            // the IFC ceiling keeps the gap the room closed.
                            Element::Ceiling(c) => crate::room_outline::outside_area(&c.boundary, &c.openings, regions) > 1.0,
                            _ => false,
                        }
                })
                .unwrap_or_default(),
            _ => crate::room_outline::regions_at(m, e, None).map(|regions| regions.to_vec()).unwrap_or_default(),
        };
        if regions.is_empty() {
            continue;
        }
        let (host, level) = match e {
            Element::Floor(f) => (hosts.get(id).map(|h| h.0), f.level),
            Element::Ceiling(c) => (hosts.get(id).map(|h| h.0), c.level),
            Element::Wall(w) => (placed.get(id).map(|p| p.0), w.level),
            _ => continue,
        };
        let (Some(host), Some(&(_, storey))) = (host, storeys.get(&level)) else { continue };
        let mut parts = Vec::new();
        for (i, region) in regions.iter().enumerate() {
            let layers = crate::room_outline::region_layers(m, e, region, None);
            let depth: f64 = layers.iter().map(|l| l.thickness.max(0.0)).sum();
            let (profile, bottom, rise, axis, offset) = match e {
                Element::Floor(f) => {
                    // The cell's top: the element's plus its rise, its
                    // structure staying put and its finish growing up, as
                    // drawn — body and layer set usage alike.
                    let top_cell = m.floor_top_offset_at(f, None) + m.floor_region_rise(e, region, None);
                    (w.profile(&region.boundary, &region.openings), top_cell - depth, depth, ".AXIS3.", real(top_cell))
                }
                Element::Ceiling(_) => {
                    // The cell's own underside, the structure staying
                    // put and its lining dropping the finished face, as
                    // drawn — body and layer set usage alike.
                    let bottom_cell = m.ceiling_region_bottom_offset_at(e, region, None);
                    (w.profile(&region.boundary, &region.openings), bottom_cell, depth, ".AXIS3.", real(bottom_cell + depth))
                }
                Element::Wall(wall) => {
                    let Some([from, to]) = region.span else { continue };
                    let length = wall.start.dist(wall.end);
                    if length <= 0.0 {
                        continue;
                    }
                    let dir = (wall.end - wall.start) * (1.0 / length);
                    let (ext, int) = walls::faces(m, wall);
                    let ring = vec![
                        wall.start + dir * from + dir.perp() * ext,
                        wall.start + dir * to + dir.perp() * ext,
                        wall.start + dir * to + dir.perp() * int,
                        wall.start + dir * from + dir.perp() * int,
                    ];
                    let base = m.own_base(wall) - m.elevation(wall.level);
                    (w.profile(&ring, &[]), base, m.own_top(wall) - m.own_base(wall), ".AXIS2.", real(ext))
                }
                _ => continue,
            };
            if rise <= 0.0 {
                continue;
            }
            let at = w.place(Some(storey), (0.0, 0.0, 0.0), None);
            let shape = w.body(profile, bottom, rise, &[]);
            let name_of = |guid: Option<crate::model::Guid>| {
                guid.and_then(|g| m.elements.id(g)).and_then(|room| match m.elements.get(room) {
                    Some(Element::Room(r)) => Some(r.name.clone()),
                    _ => None,
                })
            };
            // A wall stretch is named by the rooms against its faces, each face's
            // finish its own; a slab region by its room.
            let room_name = match (name_of(region.exterior_room), name_of(region.interior_room)) {
                (Some(ext), Some(int)) => format!("{ext} / {int}"),
                (Some(name), None) | (None, Some(name)) => name,
                (None, None) => name_of(region.room).or_else(|| region.name.clone()).unwrap_or_else(|| "Rest".to_string()),
            };
            let part = w.add(format!(
                "IFCBUILDINGELEMENTPART({},$,$,$,{},#{at},#{shape},'{id}',.USERDEFINED.)",
                w.guid(REGION_PART, w.part(*id, i)),
                s(&format!("Room region: {room_name}"))
            ));
            parts.push(part);
            if !layers.is_empty() {
                let set = layer_set(&mut w, &format!("{} region {}", e.category(), i + 1), &layers);
                let usage = w.add(format!("IFCMATERIALLAYERSETUSAGE(#{set},{axis},.NEGATIVE.,{offset},$)"));
                w.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{part}),#{usage})", w.guid(REGION_MATERIALS, w.part(*id, i))));
            }
        }
        if !parts.is_empty() {
            w.add(format!("IFCRELAGGREGATES({},$,$,$,#{host},({}))", w.guid(REGION_PARTS, *id), refs(&parts)));
        }
    }
    // A system is an IfcSystem its runs are assigned to; its GlobalIds follow its name, so they stay when another is added.
    for (name, members) in &systems {
        let key = key_of(name);
        let system = w.add(format!("IFCSYSTEM({},$,{},$,$)", w.guid(SYSTEMS, key), s(name)));
        w.add(format!("IFCRELASSIGNSTOGROUP({},$,$,$,({}),$,#{system})", w.guid(SYSTEM_MEMBERS, key), refs(members)));
    }
    // Each routed run's ends and each component's connectors of a carrier are ports nested in their product, and two that meet
    // are joined (`routing::exchange`): IFC4's IfcDistributionPort, IfcRelNests and IfcRelConnectsPorts.
    ports(&mut w, m, &products, &storeys);
    // A distribution system is an IfcDistributionSystem, electrical, its boards assigned to it and the building it serves.
    let mut distribution_entity: BTreeMap<&str, u64> = BTreeMap::new();
    for (name, members) in &distribution {
        let key = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let system = w.add(format!("IFCDISTRIBUTIONSYSTEM({},$,{},$,$,$,.ELECTRICAL.)", w.guid(DISTRIBUTION, key), s(name)));
        distribution_entity.insert(name, system);
        w.add(format!("IFCRELASSIGNSTOGROUP({},$,$,$,({}),$,#{system})", w.guid(DISTRIBUTION_MEMBERS, key), refs(members)));
        w.add(format!("IFCRELSERVICESBUILDINGS({},$,$,$,#{system},(#{building}))", w.guid(DISTRIBUTION_SERVES, key)));
    }
    // A circuit is an IfcDistributionCircuit in the system of its board: its devices assigned to it with its breaker (an
    // IfcProtectiveDevice, which has no place of its own), and the rest of what it holds in a property set of BIMCraft's.
    for (&id, e) in m.elements.iter() {
        let Element::Circuit(c) = e else { continue };
        let Some(board) = m.elements.id(c.panel) else { continue };
        let name = if c.name.trim().is_empty() { format!("Circuit {}", c.number) } else { c.name.clone() };
        let circuit = w.add(format!("IFCDISTRIBUTIONCIRCUIT({},$,{},$,$,$,.ELECTRICAL.)", w.guid(ELEMENT, id), s(&name)));
        let breaker = w.add(format!(
            "IFCPROTECTIVEDEVICE({},$,{},$,$,$,$,$,.CIRCUITBREAKER.)",
            w.guid(BREAKER, id),
            s(&format!("Breaker {}", c.number))
        ));
        let device = [
            w.add(format!("IFCPROPERTYSINGLEVALUE('NumberOfPoles',$,IFCINTEGER({}),$)", c.poles)),
            w.add(format!(
                "IFCPROPERTYSINGLEVALUE('{}',$,IFCELECTRICCURRENTMEASURE({}),$)",
                w.schema.device_ratings()[0],
                real(c.rating_a)
            )),
        ];
        w.define(breaker, "Pset_ElectricalDeviceCommon", &device, (BREAKER_PROPERTIES, BREAKER_DEFINES), id);
        let mut members: Vec<u64> = c.devices.iter().filter_map(|g| products.get(&m.elements.id(*g)?).copied()).collect();
        members.push(breaker);
        w.add(format!("IFCRELASSIGNSTOGROUP({},$,$,$,({}),$,#{circuit})", w.guid(CIRCUIT_MEMBERS, id), refs(&members)));
        let system = match m.elements.get(board) {
            Some(Element::Component(b)) => {
                b.panel.as_ref().and_then(|p| p.distribution.as_deref()).and_then(|d| distribution_entity.get(d))
            }
            _ => None,
        };
        if let Some(system) = system {
            w.add(format!("IFCRELAGGREGATES({},$,$,$,#{system},(#{circuit}))", w.guid(CIRCUIT_PARTS, id)));
        }
        let mut props = vec![
            w.add(format!("IFCPROPERTYSINGLEVALUE('Number',$,IFCINTEGER({}),$)", c.number)),
            w.add(format!("IFCPROPERTYSINGLEVALUE('Rating',$,IFCELECTRICCURRENTMEASURE({}),$)", real(c.rating_a))),
            w.add(format!("IFCPROPERTYSINGLEVALUE('Poles',$,IFCINTEGER({}),$)", c.poles)),
            w.add(format!("IFCPROPERTYSINGLEVALUE('DemandFactor',$,IFCREAL({}),$)", real(c.demand_factor))),
            w.text_property("Panel", Some("The GlobalId of the board it is on"), &compress(c.panel.as_u128())),
        ];
        if let Some(v) = &c.voltage {
            props.push(w.text_property("Voltage", None, v));
        }
        if !c.classification.is_empty() {
            props.push(w.text_property("Classification", None, &c.classification));
        }
        if let Some(wires) = c.wires.as_ref().and_then(|x| serde_json::to_string(x).ok()) {
            props.push(w.text_property("Wires", Some("JSON: the section of each conductor, mm², in a wire type of the project"), &wires));
        }
        w.define(circuit, CIRCUIT_SET, &props, (CIRCUIT_PROPERTIES, CIRCUIT_DEFINES), id);
    }
    for (level, (storey, _)) in &storeys {
        if let Some(items) = contained.get(level) {
            w.add(format!(
                "IFCRELCONTAINEDINSPATIALSTRUCTURE({},$,$,$,({}),#{storey})",
                w.guid(CONTAINS, m.elements.id(*level).unwrap_or_default()),
                refs(items)
            ));
        }
        if let Some(items) = spaces.get(level) {
            w.add(format!(
                "IFCRELAGGREGATES({},$,$,$,#{storey},({}))",
                w.guid(SPACES, m.elements.id(*level).unwrap_or_default()),
                refs(items)
            ));
        }
    }
    // Join Geometry (T23): each pair said to be joined, the element that cuts relating, the one it cuts related. Neither body
    // is clipped: each goes out whole, for IfcRelConnectsElements connects two elements and changes neither's shape. A join
    // naming a curtain wall or a wall in a curtain panel's place (made before its type became a curtain one) cuts nothing in
    // 3D or in a section (`view3d::join_voids`), so it isn't written either ([`Model::curtain_refusal`]).
    for (&id, e) in &m.elements {
        let Some(&cut) = products.get(&id) else { continue };
        if m.curtain_refusal(id).is_some() {
            continue;
        }
        for g in e.joined_by() {
            let Some(by) = m.elements.id(*g).filter(|by| m.curtain_refusal(*by).is_none()) else { continue };
            let Some(&cutter) = products.get(&by) else { continue };
            let key = mix(by) ^ id;
            w.add(format!("IFCRELCONNECTSELEMENTS({},$,$,$,$,#{cutter},#{cut})", w.guid(JOINS, key)));
        }
    }
    // Each element's values of the project's parameters: in the set its parameter names for its category, else a property set
    // of its own, `Project Parameters`; lengths in the file's millimetres. A classification's codes go as references: a table's
    // first (`classify`), then those of a parameter's own classification that no table wrote.
    let by_tables = classify(&mut w, m, &products);
    let mut classified: BTreeMap<(&str, &str), Vec<u64>> = BTreeMap::new();
    for (&id, &ent) in &products {
        let Some(e) = m.elements.get(id) else { continue };
        let Some(params) = e.params() else { continue };
        let mut sets: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
        // A type parameter goes out on each element of the type: IFC has it where a reader of the element looks.
        let of_type = m.parameters.iter().filter(|(_, p)| p.scope == crate::model::Scope::Type).filter_map(|(n, p)| {
            let mine = p.categories.iter().any(|c| c == e.category());
            Some((n, mine.then(|| crate::parameters::value_of(m, e, n, p)).flatten()?))
        });
        for (name, v) in params.iter().chain(of_type) {
            // The project's parameters for its category: a component's family's values are its family's.
            let Some(p) = m.parameters.get(name).filter(|p| p.categories.iter().any(|c| c == e.category())) else { continue };
            if by_tables.contains(&(name.as_str(), ent)) {
                continue;
            }
            if p.classification.is_some() {
                if let Some(code) = v.as_str().filter(|c| !c.trim().is_empty()) {
                    classified.entry((name.as_str(), code)).or_default().push(ent);
                }
                continue;
            }
            let set = p.sets.get(e.category()).map_or(PARAMETERS, String::as_str);
            // A typed stair's `Reference` is its type's, written with it.
            let typed = matches!(e, Element::Stair(st) if !st.type_name.is_empty());
            if own_property(set, name)
                || (typed && set == "Pset_StairCommon" && name == "Reference")
                || (set == "Pset_WallCommon" && name == "LoadBearing" && p.kind != ParameterKind::YesNo)
            {
                continue;
            }
            let value = match (p.kind, v, v.as_f64()) {
                (ParameterKind::Text | ParameterKind::Key, Value::String(t), _) => format!("IFCTEXT({})", s(t)),
                (ParameterKind::Image, v, _) => match crate::photos::name(m, v) {
                    Some(name) => format!("IFCTEXT({})", s(name)),
                    None => continue,
                },
                (ParameterKind::Number, _, Some(x)) => format!("IFCREAL({})", real(x)),
                (ParameterKind::Length, _, Some(x)) => format!("IFCLENGTHMEASURE({})", real(x)),
                (ParameterKind::Integer, _, Some(x)) => format!("IFCINTEGER({})", x as i64),
                (ParameterKind::Area, _, Some(x)) => format!("IFCAREAMEASURE({})", real(x)),
                (ParameterKind::Volume, _, Some(x)) => format!("IFCVOLUMEMEASURE({})", real(x)),
                (ParameterKind::Angle, _, Some(x)) => format!("IFCPLANEANGLEMEASURE({})", real(x.to_radians())),
                (ParameterKind::YesNo, Value::Bool(b), _) => format!("IFCBOOLEAN({})", if *b { ".T." } else { ".F." }),
                _ => continue,
            };
            sets.entry(set).or_default().push(w.add(format!("IFCPROPERTYSINGLEVALUE({},$,{value},$)", s(name))));
        }
        let common = common_pset(m, e);
        for (set, props) in sets {
            if set == PARAMETERS {
                w.define(ent, PARAMETERS, &props, (PROPERTIES, DEFINES), id);
            } else if let Some(c) = common.filter(|c| *c == set) {
                // The element's `Pset_*Common` is written once, with what the export says in it.
                w.common.entry(id).or_insert((ent, c, Vec::new())).2.extend(props);
            } else {
                w.sets.entry((ent, set.to_string())).or_insert((id, Vec::new())).1.extend(props);
            }
        }
    }
    // Each classification system the project's parameters hold codes of, an `IfcClassification`; each code in it a reference,
    // associated with the elements holding it.
    for ((name, code), ents) in &classified {
        let Some(c) = m.parameters.get(*name).and_then(|p| p.classification.as_ref()) else { continue };
        let system = w.classification(&c.system, c.edition.as_deref());
        let reference = w.add(format!("IFCCLASSIFICATIONREFERENCE($,{},$,#{system},$,$)", s(code)));
        let key = key_of(&format!("{name}\u{0}{code}"));
        w.add(format!("IFCRELASSOCIATESCLASSIFICATION({},$,$,$,({}),#{reference})", w.guid(CLASSIFIED, key), refs(ents)));
    }
    // A placed device's connector (the power one, else the first electrical one; a pipe's waits for IFC's ports): `Pset_ElectricalDeviceCommon`, with the poles, and for a power
    // connector the power factor and the voltage (IFC4's types: a ratio, and a bounded value with its set point), and `BIMCraft_Connector` with what IFC has no property for.
    for (&id, &ent) in &products {
        let Some(Element::Component(cp)) = m.elements.get(id) else { continue };
        let Some(connectors) = m.families.get(&cp.family).and_then(|f| f.connector_values(&cp.type_name, &cp.params).ok()) else {
            continue;
        };
        let Some(c) = connectors.iter().find(|c| c.kind == ConnectorKind::Power).or(connectors.iter().find(|c| c.kind.electrical())) else {
            continue;
        };
        let power = c.kind == ConnectorKind::Power;
        let mut device = vec![w.add(format!("IFCPROPERTYSINGLEVALUE('NumberOfPoles',$,IFCINTEGER({}),$)", c.poles))];
        if power {
            device.push(w.add(format!("IFCPROPERTYSINGLEVALUE('PowerFactor',$,IFCNORMALISEDRATIOMEASURE({}),$)", real(c.power_factor))));
            let voltage = w.schema.device_ratings()[1];
            device.push(w.add(format!("IFCPROPERTYBOUNDEDVALUE('{voltage}',$,$,$,$,IFCELECTRICVOLTAGEMEASURE({}))", real(c.voltage))));
        }
        w.define(ent, DEVICE_SET, &device, (DEVICE, DEVICE_DEFINES), id);
        let system = serde_json::to_value(c.system).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let mut own = vec![w.text_property("System", None, &system)];
        if !c.classification.is_empty() {
            own.push(w.text_property("Classification", None, &c.classification));
        }
        if power {
            own.push(w.add(format!("IFCPROPERTYSINGLEVALUE('LoadVA',$,IFCREAL({}),$)", real(c.load_va))));
            for (k, va) in c.load_va_by_phase.iter().enumerate() {
                own.push(w.add(format!("IFCPROPERTYSINGLEVALUE('LoadVAPhase{}',$,IFCREAL({}),$)", k + 1, real(*va))));
            }
        }
        w.define(ent, CONNECTOR_SET, &own, (CONNECTOR, CONNECTOR_DEFINES), id);
    }
    // A phased project's elements say what the work does to them, as IFC's `Status` (PEnum_ElementStatus) in their `Pset_*Common`: taken down in
    // any phase, DEMOLISH (TEMPORARY when made in that phase too); made in the first phase, EXISTING; else NEW. A door or a
    // window with no phase of its own follows its wall. A project with no phases says nothing: all of it is new work.
    if phasing::any(m) {
        for (&id, &ent) in &products {
            let Some(e) = m.elements.get(id) else { continue };
            let Some(pset) = common_pset(m, e) else { continue };
            let curtain = matches!(e, Element::Wall(wl) if crate::curtain::pattern(m, wl).is_some());
            let pset = if curtain { "Pset_CurtainWallCommon" } else { pset };
            let Some(status) = ifc_status(m, e) else { continue };
            let p = w.add(format!("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('{status}')),$)"));
            w.common.entry(id).or_insert((ent, pset, Vec::new())).2.push(p);
        }
    }
    for (id, (ent, pset, props)) in std::mem::take(&mut w.common) {
        w.define(ent, pset, &props, (COMMON, COMMON_DEFINES), id);
    }
    // The project parameters' values in sets of other programs': a set of each name an element.
    for ((ent, set), (id, props)) in std::mem::take(&mut w.sets) {
        let role = key_of(&set) | 1 << 63;
        w.define(ent, &set, &props, (role, role ^ 1), id);
    }
    w.write_types(m);
    w.write_classifications();
    // Each element's phase and design option, in a property set of its own. The first phase is no value in a
    // model; here an element holding another value names it as its `Phase Created` (said to be implied), for
    // another tool to read. A door or a window holds only what it says: one with no phase follows its wall.
    for (&id, &ent) in &products {
        let Some(e) = m.elements.get(id) else { continue };
        let Some(params) = e.params() else { continue };
        let held = |key: &str| params.get(key).and_then(Value::as_str);
        let [created, demolished, option] = [phasing::CREATED, phasing::DEMOLISHED, phasing::OPTION].map(held);
        if created.is_none() && demolished.is_none() && option.is_none() {
            continue;
        }
        let follows = matches!(e, Element::Door(_) | Element::Window(_));
        let first = m.phases.first().map(String::as_str).filter(|_| !follows);
        let props: Vec<u64> = [
            (phasing::CREATED, created.or(first), created.is_none().then_some(IMPLIED)),
            (phasing::DEMOLISHED, demolished, None),
            (phasing::OPTION, option, None),
        ]
        .into_iter()
        .filter_map(|(name, value, note)| Some(w.text_property(name, note, value?)))
        .collect();
        w.define(ent, PHASING, &props, (PHASED, PHASED_DEFINES), id);
    }
    // The project's phases, in order, when it uses any of it, with the phase filters, overrides and design option
    // sets that differ from what a project read from IFC starts with, as the JSON a project file holds them in. The
    // phases and filters a project in another language starts with are nothing it uses.
    // ponytail: JSON inside an IfcText, which only BIMCraft reads; IfcComplexProperty records if another tool needs them.
    let changed = [
        (ui_msg!("Phase Filters"), !phasing::is_default_filters(&m.phase_filters), serde_json::to_string(&m.phase_filters)),
        ("Phase Overrides", !phasing::is_new_project_overrides(&m.phase_overrides), serde_json::to_string(&m.phase_overrides)),
        ("Design Option Sets", !m.option_sets.is_empty(), serde_json::to_string(&m.option_sets)),
    ];
    let own = (phasing::phases(m.language), phasing::filters(m.language));
    let used = phasing::any(m)
        || m.phases != own.0
        || m.phase_filters != own.1
        || !phasing::is_new_project_overrides(&m.phase_overrides)
        || !m.option_sets.is_empty();
    if used {
        let phases: Vec<String> = m.phases.iter().map(|p| format!("IFCTEXT({})", s(p))).collect();
        let mut props = vec![w.add(format!("IFCPROPERTYLISTVALUE('Phases',$,({}),$)", phases.join(",")))];
        for (name, _, json) in changed.into_iter().filter(|(_, changed, _)| *changed) {
            if let Ok(json) = json {
                props.push(w.text_property(name, None, &json));
            }
        }
        w.define(project, PHASING, &props, (PHASED, PHASED_DEFINES), 0);
    }

    // The components standing in each room, referenced in its space (IFC4's "also in"), after everything else, so the rest
    // of the file is as it was without them.
    if reference_rooms {
        for (room, items) in in_rooms {
            if let Some(space) = products.get(&room) {
                w.add(format!("IFCRELREFERENCEDINSPATIALSTRUCTURE({},$,$,$,({}),#{space})", w.guid(REFERENCED, room), refs(&items)));
            }
        }
    }

    let app = s(&format!("BIMCraft {}", env!("CARGO_PKG_VERSION")));
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [{}]'),'2;1');\n\
         FILE_NAME({},'{}',(''),(''),{app},{app},'');\nFILE_SCHEMA(('{}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        schema.view(),
        s(&format!("{}.ifc", m.name)),
        utc(now),
        schema.name(),
        w.out
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn step_strings_escape_quotes_backslashes_and_other_scripts() {
        assert_eq!(s("it's"), "'it''s'");
        assert_eq!(s(r"a\b"), r"'a\\b'");
        assert_eq!(s("Área"), r"'\X2\00C1\X0\rea'");
        // Past the Basic Multilingual Plane, UCS-4: as IFC readers expect, not UTF-16's surrogates.
        assert_eq!(s("Tile 😀"), r"'Tile \X4\0001F600\X0\'");
        assert_eq!(s("x');#9=IFCWALL("), "'x'');#9=IFCWALL('", "a name can't end the string early");
    }

    #[test]
    fn reals_always_carry_a_decimal_point() {
        assert_eq!([real(1500.0), real(0.00001), real(-0.0), real(-200.5), real(f64::NAN)], ["1500.", "0.00001", "0.", "-200.5", "0."]);
    }

    #[test]
    fn curtain_parts_at_two_addresses_never_share_a_global_id() {
        use crate::curtain::Address::{Cell, HorizontalGrid, Vertical, VerticalGrid};
        let wall: u128 = 0x1234_5678_9abc_def0_0fed_cba9_8765_4321;
        let g = |a| part_global(7, wall, a, 0);
        // Packed into one number, a column ran into the row's bits: these two shared a GlobalId.
        assert_ne!(g(Cell { column: 0, row: 1 << 30 }), g(Cell { column: 1, row: 0 }));
        // And a row past 32 bits lost its top ones.
        assert_ne!(g(Cell { column: 0, row: 1 << 32 }), g(Cell { column: 0, row: 0 }));
        assert_ne!(g(Cell { column: 2, row: 3 }), g(Vertical { column: 2, row: 3 }));
        assert_ne!(g(VerticalGrid { column: 2, row: 0 }), g(HorizontalGrid { column: 2, row: 0 }));
        // The same place on the same wall keeps its GlobalId; another wall's is another.
        assert_eq!(g(Cell { column: 2, row: 3 }), g(Cell { column: 2, row: 3 }));
        assert_ne!(g(Cell { column: 2, row: 3 }), part_global(7, wall + 1, Cell { column: 2, row: 3 }, 0));
    }

    #[test]
    fn global_ids_are_22_base64_characters_and_stable() {
        let a = guid(7, 5, 12);
        assert_eq!(a.len(), 22);
        assert!(matches!(a.as_bytes()[0], b'0'..=b'3'), "{a}");
        assert!(a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$'), "{a}");
        assert_eq!(a, guid(7, 5, 12));
        let all: BTreeSet<String> = (0..2000).flat_map(|id| [guid(7, 5, id), guid(7, 6, id), guid(8, 5, id)]).collect();
        assert_eq!(all.len(), 6000);
    }

    #[test]
    fn every_role_a_global_id_plays_has_a_number_of_its_own() {
        // Two roles of one number give two things written for one element (a wall's property set and a distribution
        // system keyed to the same number) one GlobalId, which a reader takes for one object.
        let mut seen: BTreeMap<u64, &str> = BTreeMap::new();
        // The modules under it write with the same numbers.
        let sources =
            [include_str!("ifc.rs"), include_str!("ifc/members.rs"), include_str!("ifc/hvac.rs"), include_str!("ifc/coverings.rs")];
        for line in sources.iter().flat_map(|s| s.lines()) {
            let Some((name, value)) = line.strip_prefix("const ").and_then(|rest| rest.split_once(": u64 = ")) else { continue };
            let n: u64 = value.trim_end_matches(';').parse().unwrap_or_else(|_| panic!("{line}"));
            if let Some(other) = seen.insert(n, name) {
                panic!("{other} and {name} are both role {n}: give the newer one a number no role has");
            }
        }
        assert!(seen.len() > 40, "the roles are read from the source: {seen:?}");
    }

    #[test]
    fn timestamps_are_utc_iso_dates() {
        assert_eq!(utc(0), "1970-01-01T00:00:00");
        assert_eq!(utc(951_868_800), "2000-03-01T00:00:00");
        assert_eq!(utc(1_000_000_000), "2001-09-09T01:46:40");
    }

    fn sample_ifc() -> String {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        export(&s.model)
    }

    #[test]
    fn the_export_has_the_spatial_tree_and_every_element() {
        let f = sample_ifc();
        assert!(f.starts_with("ISO-10303-21;") && f.trim_end().ends_with("END-ISO-10303-21;"));
        assert!(f.contains("FILE_SCHEMA(('IFC4'));"));
        let n = |e: &str| f.matches(&format!("={e}(")).count();
        assert_eq!([n("IFCPROJECT"), n("IFCSITE"), n("IFCBUILDING"), n("IFCBUILDINGSTOREY")], [1, 1, 1, 2]);
        assert_eq!([n("IFCWALL"), n("IFCDOOR"), n("IFCWINDOW"), n("IFCSLAB"), n("IFCSPACE")], [7, 4, 5, 1, 4]);
        assert_eq!([n("IFCOPENINGELEMENT"), n("IFCRELVOIDSELEMENT"), n("IFCRELFILLSELEMENT")], [9, 9, 9]);
        assert!(f.contains("'Kitchen'"), "rooms keep their names");
    }

    #[test]
    fn components_export_as_their_categorys_elements_with_their_materials() {
        let mut s = Session::new();
        s.script(
            r#"component {"family": "Table", "type": "1600 x 900", "at": [2000, 3000], "angle": 30}
               component {"family": "WC", "at": [500, 0], "mirrored": true}"#,
        )
        .unwrap();
        let f = export(&s.model);
        let n = |e: &str| f.matches(&format!("={e}(")).count();
        assert_eq!([n("IFCFURNITURE"), n("IFCSANITARYTERMINAL")], [1, 1]);
        assert!(f.contains("'Table:1600 x 900'"), "named by family and type, as Revit names them");
        // Each form a closed face set: the table's top and four legs, the WC's three parts.
        assert_eq!(n("IFCTRIANGULATEDFACESET"), 8);
        // Each material once, its colour styling the forms made of it.
        assert_eq!(n("IFCMATERIAL"), 2);
        assert!(f.contains("IFCMATERIAL('Timber'") && f.contains("IFCMATERIAL('Porcelain'"));
        assert_eq!([n("IFCSTYLEDITEM"), n("IFCRELASSOCIATESMATERIAL")], [2 + 8, 2]);
        // In their storey.
        let table = f.lines().find(|l| l.contains("=IFCFURNITURE(")).and_then(|l| l.split('=').next()).unwrap().to_string();
        assert!(
            f.lines().any(|l| l.contains("IFCRELCONTAINEDINSPATIALSTRUCTURE(") && l.contains(&format!("{table},"))
                || l.contains(&format!("{table})")))
        );
    }

    #[test]
    fn family_doors_and_windows_export_their_forms_as_face_sets_in_their_materials() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}
               door {"at": [2000, 0], "family": "Single Door", "type": "800 x 2100"}
               window {"at": [8000, 3000], "family": "Casement Window"}
               door {"at": [5000, 0]}"#,
        )
        .unwrap();
        let f = export(&s.model);
        dangling(&f);
        let n = |e: &str| f.matches(&format!("={e}(")).count();
        assert_eq!([n("IFCDOOR"), n("IFCWINDOW"), n("IFCOPENINGELEMENT")], [2, 1, 3]);
        assert!(f.contains("'Single Door:800 x 2100'") && f.contains("'Casement Window:1200 x 1500'"), "named by family and type");
        assert!(f.contains("'Single 900 x 2100'"), "a project's own type, by its name");
        // The door's forms: its jambs, head, leaf and two handles; the window's: its frame's four, and two sashes (cut
        // round their panes) with a pane each.
        assert_eq!(n("IFCTRIANGULATEDFACESET"), 6 + 4 + 4);
        // Each material they're made of written once, with the families' door and window sharing Timber; each of the two made of its set.
        for material in ["Timber", "Metal", "Glass"] {
            assert!(f.contains(&format!("IFCMATERIAL('{material}'")), "{material}");
        }
        assert_eq!(n("IFCRELASSOCIATESMATERIAL"), 2, "the family door and the family window; the plain door has none");
    }

    #[test]
    fn compound_curved_and_attached_walls_export_their_layers_and_shapes() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "wall", "name": "Cavity", "layers": [{"function": "finish", "material": "Brick", "thickness": 100}, {"function": "structure", "material": "Concrete block", "thickness": 200}]}
               wall {"points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]], "type": "Cavity"}
               wall {"points": [[8000, 0], [0, 0]], "arc": -60, "type": "Cavity", "location": "interior-finish"}
               window {"at": [4000, -1100]}
               roof {"gable": true, "boundary": [[-600, -1800], [8600, -1800], [8600, 6600], [-600, 6600]]}
               modify {"ids": [100002, 100004], "attach_top": 100007}
               door {"at": [4000, 6000]}"#,
        )
        .unwrap();
        let f = export(&s.model);
        let n = |e: &str| f.matches(&format!("={e}(")).count();
        assert_eq!([n("IFCMATERIAL"), n("IFCMATERIALLAYER"), n("IFCMATERIALLAYERSET")], [2, 2, 1]);
        // One use for the walls on their centre lines, one for the curved one on its interior face.
        assert_eq!([n("IFCMATERIALLAYERSETUSAGE"), n("IFCRELASSOCIATESMATERIAL")], [2, 2]);
        assert!(
            f.contains("IFCMATERIALLAYERSETUSAGE(") && f.contains(".AXIS2.,.NEGATIVE.,150.,$)") && f.contains(".AXIS2.,.NEGATIVE.,300.,$)")
        );
        assert!(f.contains("IFCMATERIALLAYER(#") && f.contains("'LoadBearing'") && f.contains("'Brick'"));
        // The walls attached to the roof, and the roof, as closed shells; the others swept up.
        assert_eq!(f.matches("'Body','Brep'").count(), 3);
        assert_eq!([n("IFCWALL"), n("IFCOPENINGELEMENT"), n("IFCWINDOW")], [4, 2, 1]);
        // Every hole, through a straight wall or a curved one, has a size.
        for line in f.lines().filter(|l| l.contains("=IFCRECTANGLEPROFILEDEF(")) {
            assert!(!line.contains(",0.)") && !line.contains(",0.,"), "{line}");
        }
        dangling(&f);
    }

    #[test]
    fn a_rooms_colour_styles_the_solid_of_its_spaces_body() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}
               room {"point": [4000, 3000]}"#,
        )
        .unwrap();
        let styled = |f: &str| f.matches("=IFCSTYLEDITEM(").count();
        let plain = styled(&export(&s.model));
        let room = s.model.elements.iter().find(|(_, e)| e.category() == "room").map(|(id, _)| *id).unwrap();
        assert!(room >= crate::ids::FIRST_ID);
        s.execute("type", &json!({"category": "room", "name": "Standard", "colour": [214, 229, 210]})).unwrap();
        let f = export(&s.model);
        dangling(&f);
        assert_eq!(styled(&f), plain + 1, "one style, for the one room with a colour");
        // `#n=...` of reference `#n`, and the first reference in it after `after`.
        let line = |n: &str| f.lines().find(|l| l.starts_with(&format!("{n}="))).unwrap_or_else(|| panic!("no {n}")).to_string();
        let after = |l: &str, after: &str| {
            format!("#{}", l.split_once(after).unwrap().1.chars().take_while(char::is_ascii_digit).collect::<String>())
        };
        // The space's body, its shape's representation's solid: the item its style is on.
        let space = f.lines().find(|l| l.contains("=IFCSPACE(")).unwrap();
        let shape = space.split(',').nth(6).unwrap();
        let solid = after(&line(&after(&line(shape), "(#")), ",(#");
        assert!(line(&solid).contains("=IFCEXTRUDEDAREASOLID("), "{}", line(&solid));
        let item = f.lines().find(|l| l.contains(&format!("=IFCSTYLEDITEM({solid},"))).unwrap();
        // Its surface style shades it in the room's colour.
        let shading = after(&line(&after(item, ",(#")), ",(#");
        let colour = line(&after(&line(&shading), "(#"));
        let [r, g, b] = [214.0, 229.0, 210.0].map(|c: f64| real(c / 255.0));
        assert!(colour.ends_with(&format!("=IFCCOLOURRGB($,{r},{g},{b});")), "{colour}");
    }

    /// Every reference in `f` points at an entity written once.
    fn dangling(f: &str) {
        let mut defined = BTreeSet::new();
        let mut referenced = BTreeSet::new();
        for line in f.lines().filter(|l| l.starts_with('#')) {
            let (head, body) = line.split_once('=').unwrap();
            assert!(defined.insert(head[1..].parse::<u64>().unwrap()), "{head} written twice");
            for r in body.split('#').skip(1) {
                referenced.insert(r.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u64>().unwrap());
            }
        }
        let dangling: Vec<_> = referenced.difference(&defined).collect();
        assert!(dangling.is_empty(), "dangling references: {dangling:?}");
    }

    #[test]
    fn every_reference_points_at_an_entity_written_once() {
        let f = sample_ifc();
        let mut defined = BTreeSet::new();
        let mut referenced = BTreeSet::new();
        for line in f.lines().filter(|l| l.starts_with('#')) {
            let (head, body) = line.split_once('=').unwrap();
            assert!(defined.insert(head[1..].parse::<u64>().unwrap()), "{head} written twice");
            for r in body.split('#').skip(1) {
                referenced.insert(r.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u64>().unwrap());
            }
        }
        let dangling: Vec<_> = referenced.difference(&defined).collect();
        assert!(dangling.is_empty(), "dangling references: {dangling:?}");
    }

    /// The numbers of the entities of kind `kind` in `f`, in the order they're written.
    fn of_kind(f: &str, kind: &str) -> Vec<u64> {
        f.lines().filter(|l| l.contains(&format!("={kind}("))).filter_map(|l| l[1..].split('=').next()?.parse().ok()).collect()
    }

    /// The properties of the `BIMCraft_Phasing` set of entity `#ent`, as written, in the set's order; none when it has no such set.
    fn phasing_of(f: &str, ent: u64) -> Vec<String> {
        set_of(f, ent, PHASING)
    }

    /// The properties of set `name` of entity `#ent`, as written, in the set's order; none when it has no such set.
    fn set_of(f: &str, ent: u64, name: &str) -> Vec<String> {
        let body = |n: &str| -> String {
            let line = f.lines().find(|l| l.starts_with(&format!("#{n}="))).unwrap_or_else(|| panic!("no #{n}"));
            line.split_once('=').unwrap().1.trim_end_matches(';').to_string()
        };
        for rel in f.lines().filter(|l| l.contains("=IFCRELDEFINESBYPROPERTIES(")) {
            // `#7=IFCRELDEFINESBYPROPERTIES('guid',$,$,$,(#12,#13),#40);`
            let (related, set) = rel.split_once("$,$,$,(").unwrap().1.split_once("),#").unwrap();
            if !related.split(',').any(|r| r == format!("#{ent}")) {
                continue;
            }
            let set = body(set.trim_end_matches(");").trim_end_matches(';').trim_end_matches(')'));
            if !set.contains(&format!("'{name}'")) {
                continue;
            }
            let props = set.rsplit_once(",(").unwrap().1.trim_end_matches(')');
            return props.split(',').map(|p| body(p.trim_start_matches('#'))).collect();
        }
        Vec::new()
    }

    /// A text property as BIMCraft writes one: `note` is its description, `$` for none.
    fn text_property(name: &str, note: &str, value: &str) -> String {
        format!("IFCPROPERTYSINGLEVALUE('{name}',{note},IFCTEXT('{value}'),$)")
    }

    #[test]
    fn phases_and_design_options_go_out_in_a_property_set_of_each_element_that_holds_one() {
        use crate::graphics::testing::{house, run};
        let implied = s(IMPLIED);
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        for (id, held) in [
            (walls[1], json!({"Phase Created": "New Construction"})),
            (walls[2], json!({"Phase Demolished": "Demolition", "Design Option": "Facade: Glass"})),
            (walls[3], json!({"Phase Created": "Existing"})),
            (door, json!({"Phase Demolished": "Demolition"})),
        ] {
            run(&mut s, "modify", json!({"id": id, "params": held}));
        }
        let f = export(&s.model);
        let wall = of_kind(&f, "IFCWALL");
        assert_eq!(phasing_of(&f, wall[0]), Vec::<String>::new(), "made in the first phase and in no option: nothing to say");
        assert_eq!(phasing_of(&f, wall[1]), [text_property("Phase Created", "$", "New Construction")]);
        assert_eq!(
            phasing_of(&f, wall[2]),
            [
                text_property("Phase Created", &implied, "Existing"),
                text_property("Phase Demolished", "$", "Demolition"),
                text_property("Design Option", "$", "Facade: Glass"),
            ],
            "the first phase is named, and said to be implied"
        );
        assert_eq!(phasing_of(&f, wall[3]), [text_property("Phase Created", "$", "Existing")], "held, so not implied");
        // A door says only what it holds: naming a phase it holds none of would stop it following its wall.
        assert_eq!(phasing_of(&f, of_kind(&f, "IFCDOOR")[0]), [text_property("Phase Demolished", "$", "Demolition")]);
        // The project's phases in order, for another tool to read the elements' by, and its sets.
        let project = phasing_of(&f, of_kind(&f, "IFCPROJECT")[0]);
        assert_eq!(
            project,
            [
                "IFCPROPERTYLISTVALUE('Phases',$,(IFCTEXT('Existing'),IFCTEXT('Demolition'),IFCTEXT('New Construction')),$)".to_string(),
                text_property("Design Option Sets", "$", r#"{"Facade":{"options":["Brick","Glass"],"primary":"Brick"}}"#),
            ],
            "its filters and overrides are the usual ones, left out"
        );
        assert_eq!(f.matches(&format!("'{PHASING}'")).count(), 3 + 1 + 1, "three walls and the door hold a value; and the project");
        dangling(&f);
    }

    #[test]
    fn a_phased_projects_elements_say_what_the_work_does_to_them_in_their_common_set() {
        use crate::graphics::testing::{house, run};
        let status = |v: &str| format!("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('{v}')),$)");
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "door", json!({"at": [2000, 0]}));
        let window = run(&mut s, "window", json!({"at": [0, 3000]}))["id"].as_u64().unwrap();
        for (id, held) in [
            (walls[0], json!({"Phase Demolished": "Demolition"})),
            (walls[1], json!({"Phase Created": "New Construction"})),
            (walls[2], json!({"Phase Created": "Demolition", "Phase Demolished": "Demolition"})),
            (window, json!({"Phase Created": "New Construction"})),
        ] {
            run(&mut s, "modify", json!({"id": id, "params": held}));
        }
        let f = export(&s.model);
        let wall = of_kind(&f, "IFCWALL");
        let common = |ent| set_of(&f, ent, "Pset_WallCommon");
        assert_eq!(common(wall[0]), [status("DEMOLISH")]);
        assert_eq!(common(wall[1]), [status("NEW")]);
        assert_eq!(common(wall[2]), [status("TEMPORARY")], "made and taken down in the same phase");
        assert_eq!(common(wall[3]), [status("EXISTING")], "no value is the first phase");
        // A door with no phase of its own follows its wall; a window holding one says its own.
        assert_eq!(set_of(&f, of_kind(&f, "IFCDOOR")[0], "Pset_DoorCommon"), [status("DEMOLISH")]);
        assert_eq!(set_of(&f, of_kind(&f, "IFCWINDOW")[0], "Pset_WindowCommon"), [status("NEW")]);
        dangling(&f);
    }

    /// The net volume a member's quantity set holds is the Volume its schedule row shows: the IFC and the schedule follow one rule.
    #[test]
    fn the_ifc_quantities_equal_the_schedule() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "beam", "name": "B 300x600", "width": 300, "depth": 600, "material": "Concrete"}));
        for x in [0, 5000] {
            run(&mut s, "structural_column", json!({"at": [x, 0]}));
        }
        run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "B 300x600", "offset": 3000}));
        run(&mut s, "level", json!({"name": "L2", "elevation": 3000}));
        let boundary = json!([[-1000, -2000], [6000, -2000], [6000, 2000], [-1000, 2000]]);
        run(&mut s, "floor", json!({"boundary": boundary, "level": "L2", "structural": true}));
        run(&mut s, "footing", json!({"at": [9000, 0], "thickness": 500}));
        run(&mut s, "strip_footing", json!({"points": [[0, 8000], [5000, 8000]]}));
        let f = export(&s.model);
        let in_ifc = |class: &str, set: &str| -> Vec<f64> {
            let mut v: Vec<f64> = of_kind(&f, class).iter().map(|e| quantities_of(&f, *e, set)["NetVolume"]).collect();
            v.sort_by(f64::total_cmp);
            v
        };
        let mut in_schedule = |categories: &[&str]| -> Vec<f64> {
            let mut v = Vec::new();
            for category in categories {
                let r =
                    run(&mut s, "schedule", json!({"name": format!("Volumes of {category}"), "category": category, "fields": ["Volume"]}));
                v.extend(r["rows"].as_array().unwrap().iter().filter_map(|row| row[0].as_f64()));
            }
            v.sort_by(f64::total_cmp);
            v
        };
        for (class, set, categories) in [
            ("IFCBEAM", "Qto_BeamBaseQuantities", &["beam"][..]),
            ("IFCCOLUMN", "Qto_ColumnBaseQuantities", &["column", "structuralcolumn"][..]),
            ("IFCFOOTING", "Qto_FootingBaseQuantities", &["footing", "stripfooting"][..]),
            ("IFCSLAB", "Qto_SlabBaseQuantities", &["floor"][..]),
        ] {
            let (a, b) = (in_ifc(class, set), in_schedule(categories));
            assert!(!a.is_empty() && a.len() == b.len(), "{class}: {a:?} {b:?}");
            assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 2e-3), "{class}: the file has {a:?} and the schedule {b:?}");
        }
    }

    /// The occurrences an `IfcRelDefinesByType` of the type object `#kind` lists.
    fn occurrences_of(f: &str, kind: u64) -> Vec<u64> {
        let rel =
            f.lines().find(|l| l.contains("=IFCRELDEFINESBYTYPE(") && l.trim_end_matches(';').ends_with(&format!(",#{kind})"))).unwrap();
        let list = rel.split_once("$,$,$,(").unwrap().1.split_once("),#").unwrap().0;
        list.split(',').map(|r| r.trim_start_matches('#').parse().unwrap()).collect()
    }

    #[test]
    fn each_type_is_written_once_and_related_to_its_occurrences() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "type", json!({"category": "beam", "name": "B 150x600", "width": 150, "depth": 600}));
        for y in [0, 4000] {
            run(&mut s, "beam", json!({"points": [[0, y], [5000, y]], "type": "B 150x600", "offset": 3000}));
        }
        run(&mut s, "structural_column", json!({"at": [0, 0], "width": 300, "depth": 300}));
        run(&mut s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}));
        let f = export(&s.model);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6 * b.abs().max(1.0);
        let beams = of_kind(&f, "IFCBEAM");
        assert_eq!(beams.len(), 2);
        let kinds = of_kind(&f, "IFCBEAMTYPE");
        assert_eq!(kinds.len(), 1, "one type for the two beams");
        assert!(f.contains("IFCBEAMTYPE(") && f.contains("'B 150x600',$,$,$,$,$,$,.BEAM.)"));
        assert_eq!(occurrences_of(&f, kinds[0]), beams);
        let q = quantities_of(&f, beams[0], "Qto_BeamBaseQuantities");
        assert!(near(q["Length"], 5000.0) && near(q["CrossSectionArea"], 0.09), "{q:?}");
        // The net volume has the beam counted to its column's face where one stands at its end, so it is the gross or less.
        assert!(q["NetVolume"] > 0.0 && q["NetVolume"] <= q["GrossVolume"] + 1e-9, "{q:?}");
        assert!(near(q["GrossVolume"], 0.45) && near(q["OuterSurfaceArea"], 2.0 * (0.15 + 0.6) * 5.0), "the sides only: {q:?}");
        assert!(!q.contains_key("GrossSurfaceArea"), "outer surface and section are given apart: {q:?}");
        let columns = of_kind(&f, "IFCCOLUMN");
        let types = of_kind(&f, "IFCCOLUMNTYPE");
        assert_eq!((columns.len(), types.len()), (1, 1));
        assert_eq!(occurrences_of(&f, types[0]), columns);
        let q = quantities_of(&f, columns[0], "Qto_ColumnBaseQuantities");
        assert!(near(q["CrossSectionArea"], 0.09) && near(q["GrossVolume"], 0.09 * q["Length"] / 1e3), "{q:?}");
        assert!(near(q["OuterSurfaceArea"], 4.0 * 0.3 * q["Length"] / 1e3) && !q.contains_key("GrossSurfaceArea"), "{q:?}");
        // Walls and slabs have theirs, one for each type used.
        let walls: BTreeSet<String> =
            s.model.elements.iter().filter_map(|(_, e)| if let Element::Wall(w) = e { Some(w.type_name.clone()) } else { None }).collect();
        assert_eq!(of_kind(&f, "IFCWALLTYPE").len(), walls.len());
        assert_eq!(of_kind(&f, "IFCSLABTYPE").len(), 1, "one type for the floor");
        // The same on every export, so a diff of two shows only what changed.
        assert_eq!(data(&f), data(&export(&s.model)));
        dangling(&f);
    }

    /// What `f` holds from its DATA section on: the header's FILE_NAME carries the time to the second, so two exports a
    /// second apart differ there, and a test comparing whole files would fail on a slow machine.
    fn data(f: &str) -> &str {
        f.split_once("DATA;").expect("an IFC file has a DATA section").1
    }

    /// The entity lines of kind `class` in `f`, as written.
    fn entities(f: &str, class: &str) -> Vec<String> {
        f.lines().filter(|l| l.contains(&format!("={class}("))).map(str::to_string).collect()
    }

    /// The attributes of an entity line, as the STEP text spells them (strings with their quotes), split at the commas
    /// that are outside strings.
    fn attributes(line: &str) -> Vec<String> {
        let body = line.split_once('(').unwrap().1.strip_suffix(");").unwrap();
        let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
        for c in body.chars() {
            match c {
                '\'' => {
                    quoted = !quoted;
                    cur.push(c);
                }
                ',' if !quoted => out.push(std::mem::take(&mut cur)),
                _ => cur.push(c),
            }
        }
        out.push(cur);
        out
    }

    /// The attributes of the type object of `class` named `name` in `f`; there is one.
    fn type_object(f: &str, class: &str, name: &str) -> Vec<String> {
        let named: Vec<Vec<String>> =
            entities(f, class).iter().map(|l| attributes(l.as_str())).filter(|a| a[2] == format!("'{name}'")).collect();
        assert_eq!(named.len(), 1, "one {class} named {name}");
        named.into_iter().next().unwrap()
    }

    /// The type name of the first element of `category` in the model: a door's, window's, ceiling's or roof's.
    fn type_name_of(s: &Session, category: &str) -> String {
        s.model
            .elements
            .values()
            .filter(|e| e.category() == category)
            .find_map(|e| match e {
                Element::Door(o) | Element::Window(o) => Some(o.type_name.clone()),
                Element::Ceiling(c) => Some(c.type_name.clone()),
                Element::Roof(r) => Some(r.type_name.clone()),
                _ => None,
            })
            .unwrap()
    }

    /// The type objects of `type_class` in `f`, once every `class` occurrence in `f` is related to one of them and to no
    /// other: each occurrence listed by exactly one `IfcRelDefinesByType`.
    fn typed_once(f: &str, class: &str, type_class: &str) -> Vec<u64> {
        let types = of_kind(f, type_class);
        let mut related: Vec<u64> = types.iter().flat_map(|t| occurrences_of(f, *t)).collect();
        related.sort_unstable();
        let mut all = of_kind(f, class);
        all.sort_unstable();
        assert_eq!(related, all, "each {class} related to exactly one {type_class}");
        types
    }

    #[test]
    fn doors_windows_roofs_and_ceilings_get_type_objects_each_occurrence_related_once() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "door", json!({"at": [2000, 0]}));
        run(&mut s, "door", json!({"at": [5000, 0]}));
        run(&mut s, "window", json!({"at": [8000, 3000]}));
        run(&mut s, "ceiling", json!({"point": [4000, 3000]}));
        run(&mut s, "roof", json!({}));
        let f = export(&s.model);
        dangling(&f);
        // A door's type carries, after its PredefinedType, its OperationType, whether the occurrence's own parameters take
        // precedence (its sizes are its own: yes) and a user-defined operation (none).
        assert_eq!(typed_once(&f, "IFCDOOR", "IFCDOORTYPE").len(), 1, "one type for both doors");
        let door = type_object(&f, "IFCDOORTYPE", &type_name_of(&s, "door"));
        assert_eq!(door.len(), 13, "IfcDoorType's attributes");
        assert_eq!(door[9..].join(","), ".DOOR.,.SINGLE_SWING_LEFT.,.T.,$");
        // A window's type carries its PartitioningType the same way.
        assert_eq!(typed_once(&f, "IFCWINDOW", "IFCWINDOWTYPE").len(), 1);
        let window = type_object(&f, "IFCWINDOWTYPE", &type_name_of(&s, "window"));
        assert_eq!(window.len(), 13, "IfcWindowType's attributes");
        assert_eq!(window[9..].join(","), ".WINDOW.,.SINGLE_PANEL.,.T.,$");
        assert_eq!(typed_once(&f, "IFCCOVERING", "IFCCOVERINGTYPE").len(), 1);
        let ceiling = type_object(&f, "IFCCOVERINGTYPE", &type_name_of(&s, "ceiling"));
        assert_eq!((ceiling.len(), ceiling[9].as_str()), (10, ".CEILING."));
        assert_eq!(typed_once(&f, "IFCROOF", "IFCROOFTYPE").len(), 1);
        let roof = type_object(&f, "IFCROOFTYPE", &type_name_of(&s, "roof"));
        assert_eq!((roof.len(), roof[9].as_str()), (10, ".NOTDEFINED."), "a roof sloping 30 degrees, the default");
    }

    #[test]
    fn a_roof_type_is_flat_only_when_every_roof_of_it_is_flat() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 0}));
        let f = export(&s.model);
        dangling(&f);
        assert_eq!(typed_once(&f, "IFCROOF", "IFCROOFTYPE").len(), 1);
        assert_eq!(type_object(&f, "IFCROOFTYPE", &type_name_of(&s, "roof"))[9], ".FLAT_ROOF.");
        // A sloped roof of the same type: the type is no longer flat, and both roofs are of it.
        run(&mut s, "roof", json!({"boundary": [[10000, 0], [14000, 0], [14000, 4000], [10000, 4000]]}));
        let f = export(&s.model);
        dangling(&f);
        assert_eq!(typed_once(&f, "IFCROOF", "IFCROOFTYPE").len(), 1, "one type for both roofs");
        assert_eq!(type_object(&f, "IFCROOFTYPE", &type_name_of(&s, "roof"))[9], ".NOTDEFINED.");
    }

    #[test]
    fn components_get_type_objects_of_the_class_each_is_written_as_with_their_attribute_counts() {
        use crate::graphics::testing::run;
        // A starter family of each class a component is written as.
        let families = [
            ("Table", "IFCFURNITURE"),
            ("Kitchen Sink", "IFCSANITARYTERMINAL"),
            ("Floor Drain", "IFCWASTETERMINAL"),
            ("Elbow 90", "IFCPIPEFITTING"),
            ("Gate Valve", "IFCVALVE"),
            ("Distribution Board", "IFCELECTRICDISTRIBUTIONBOARD"),
            ("Outlet", "IFCOUTLET"),
            ("Switch", "IFCSWITCHINGDEVICE"),
            ("Ceiling Luminaire", "IFCLIGHTFIXTURE"),
            ("Air Terminal", "IFCBUILDINGELEMENTPROXY"),
        ];
        let mut s = Session::new();
        for (i, (family, _)) in families.iter().enumerate() {
            run(&mut s, "component", json!({"family": family, "at": [i as f64 * 2000.0, 0.0]}));
        }
        let f = export(&s.model);
        dangling(&f);
        for (family, class) in families {
            let type_class = format!("{class}TYPE");
            typed_once(&f, class, &type_class);
            let type_name = s
                .model
                .elements
                .values()
                .find_map(|e| match e {
                    Element::Component(cp) if cp.family == family => Some(cp.type_name.clone()),
                    _ => None,
                })
                .unwrap();
            let attrs = type_object(&f, &type_class, &format!("{family}:{type_name}"));
            // Furniture's type has its AssemblyPlace (mandatory) ahead of its PredefinedType; the others have ten attributes.
            let count = if class == "IFCFURNITURE" { 11 } else { 10 };
            // Its predefined type is its family's kind's (a kitchen sink's .SINK.), or not defined.
            let fam = s.model.families.get(family).unwrap();
            let predefined = if fam.kind.is_some() { fam.ifc().1 } else { ".NOTDEFINED.".into() };
            assert_eq!((attrs.len(), attrs[count - 1].as_str()), (count, predefined.as_ref()), "{type_class}");
            if class == "IFCFURNITURE" {
                assert_eq!(attrs[9], ".NOTDEFINED.", "its assembly place");
            }
        }
    }

    #[test]
    fn discipline_runs_get_the_type_objects_of_their_segment_classes() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "pipe", json!({"points": [[0, 6000], [6000, 6000]], "offset": 500}));
        run(&mut s, "duct", json!({"points": [[0, 7000], [6000, 7000]], "offset": 2500}));
        run(&mut s, "conduit", json!({"points": [[0, 8000], [6000, 8000]], "offset": 2500}));
        run(&mut s, "cable_tray", json!({"points": [[0, 9000], [6000, 9000]], "offset": 2700}));
        run(&mut s, "wire", json!({"points": [[0, 10000], [6000, 10000]], "offset": 2500}));
        run(&mut s, "cabling", json!({"points": [[0, 11000], [6000, 11000]], "offset": 2500}));
        let f = export(&s.model);
        dangling(&f);
        // The PredefinedType of each type is the one its runs are written with (the last attribute of each type object).
        let kinds = |class: &str| -> Vec<String> { entities(&f, class).iter().map(|l| attributes(l).pop().unwrap()).collect() };
        typed_once(&f, "IFCPIPESEGMENT", "IFCPIPESEGMENTTYPE");
        assert_eq!(kinds("IFCPIPESEGMENTTYPE"), [".RIGIDSEGMENT."]);
        typed_once(&f, "IFCDUCTSEGMENT", "IFCDUCTSEGMENTTYPE");
        assert_eq!(kinds("IFCDUCTSEGMENTTYPE"), [".RIGIDSEGMENT."]);
        // A conduit and a cable tray are both cable carrier segments, each its own type.
        assert_eq!(typed_once(&f, "IFCCABLECARRIERSEGMENT", "IFCCABLECARRIERSEGMENTTYPE").len(), 2);
        let mut carriers = kinds("IFCCABLECARRIERSEGMENTTYPE");
        carriers.sort();
        assert_eq!(carriers, [".CABLETRAYSEGMENT.", ".CONDUITSEGMENT."]);
        // A wire and structured cabling are both cable segments.
        typed_once(&f, "IFCCABLESEGMENT", "IFCCABLESEGMENTTYPE");
        let cables = kinds("IFCCABLESEGMENTTYPE");
        assert!(!cables.is_empty() && cables.iter().all(|k| k == ".CABLESEGMENT."), "{cables:?}");
    }

    /// The whole line of entity `#n` in `f`, as written.
    fn line(f: &str, n: u64) -> String {
        let head = format!("#{n}=");
        f.lines().find(|l| l.starts_with(&head)).unwrap_or_else(|| panic!("no #{n}")).to_string()
    }

    /// The number a STEP reference names: `#12` is 12.
    fn number(reference: &str) -> u64 {
        reference.trim_start_matches('#').parse().unwrap_or_else(|_| panic!("not a reference: {reference}"))
    }

    /// What `IfcRelAssociatesMaterial` gives entity `#ent`: the number of the material, set or usage. There is exactly one.
    fn material_of(f: &str, ent: u64) -> u64 {
        let given: Vec<u64> = f
            .lines()
            .filter(|l| l.contains("=IFCRELASSOCIATESMATERIAL("))
            .filter_map(|l| {
                let (list, material) = l.split_once("$,$,$,(")?.1.split_once("),#")?;
                list.split(',').any(|r| r == format!("#{ent}")).then(|| number(material.trim_end_matches(");")))
            })
            .collect();
        assert_eq!(given.len(), 1, "#{ent} is associated with one material, set or usage");
        given[0]
    }

    /// The one profile of material profile set `#set`: its material (none when `$`) and its profile definition, by number.
    fn the_profile(f: &str, set: u64) -> (Option<u64>, u64) {
        let set = attributes(&line(f, set));
        assert_eq!(set.len(), 4, "IfcMaterialProfileSet's attributes");
        let profiles = set[2].trim_matches(|c| c == '(' || c == ')');
        assert!(!profiles.contains(','), "one profile: {profiles}");
        let profile = attributes(&line(f, number(profiles)));
        assert_eq!(profile.len(), 6, "IfcMaterialProfile's attributes");
        ((profile[2] != "$").then(|| number(&profile[2])), number(&profile[3]))
    }

    /// The set and the cardinal point of the usage entity `#ent` is associated with.
    fn usage_of(f: &str, ent: u64) -> (u64, String) {
        let usage = line(f, material_of(f, ent));
        assert!(usage.contains("=IFCMATERIALPROFILESETUSAGE("), "{usage}");
        let a = attributes(&usage);
        assert_eq!((a.len(), a[2].as_str()), (3, "$"), "IfcMaterialProfileSetUsage's attributes: {usage}");
        (number(&a[0]), a[1].clone())
    }

    /// The set of the type object `#kind`, its profile definition's line and its material's line (empty when it has none).
    fn section_of(f: &str, kind: u64) -> (u64, String, String) {
        let set = material_of(f, kind);
        assert!(line(f, set).contains("=IFCMATERIALPROFILESET("), "{}", line(f, set));
        let (material, profile) = the_profile(f, set);
        (set, line(f, profile), material.map(|m| line(f, m)).unwrap_or_default())
    }

    #[test]
    fn a_beam_type_holds_its_section_in_a_material_profile_set_that_each_beam_uses() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "type", json!({"category": "beam", "name": "B 150x600", "width": 150, "depth": 600, "material": "Concrete"}));
        run(&mut s, "beam", json!({"points": [[0, 0], [5000, 0]], "type": "B 150x600", "offset": 3000}));
        run(&mut s, "beam", json!({"points": [[0, 4000], [5000, 4000]], "type": "B 150x600", "offset": 3000, "justify": "bottom"}));
        let f = export(&s.model);
        dangling(&f);
        // The type holds one set: one profile, of the type's material, a 150 by 600 rectangle.
        let kind = of_kind(&f, "IFCBEAMTYPE");
        assert_eq!(kind.len(), 1);
        let (set, profile, material) = section_of(&f, kind[0]);
        assert_eq!(of_kind(&f, "IFCMATERIALPROFILESET"), [set], "one set for the type");
        assert!(line(&f, set).contains("=IFCMATERIALPROFILESET('B 150x600',$,(#"), "{}", line(&f, set));
        assert!(material.contains("=IFCMATERIAL('Concrete'"), "{material}");
        assert!(profile.contains("=IFCRECTANGLEPROFILEDEF(.AREA."), "{profile}");
        let rectangle = attributes(&profile);
        assert_eq!((rectangle[3].as_str(), rectangle[4].as_str()), ("150.", "600."), "{profile}");
        // Both beams use the set, each by a usage with the cardinal point it is placed by: the top of its section (a beam's
        // default) is 8, its bottom 2.
        let beams = of_kind(&f, "IFCBEAM");
        assert_eq!(beams.len(), 2);
        let usages: Vec<(u64, String)> = beams.iter().map(|b| usage_of(&f, *b)).collect();
        assert!(usages.iter().all(|(of, _)| *of == set), "{usages:?}");
        let mut points: Vec<&str> = usages.iter().map(|(_, c)| c.as_str()).collect();
        points.sort_unstable();
        assert_eq!(points, ["2", "8"]);
        // The profile is written once, and both bodies sweep it.
        assert_eq!(of_kind(&f, "IFCRECTANGLEPROFILEDEF").len(), 1);
        let shared = the_profile(&f, set).1;
        let swept = entities(&f, "IFCEXTRUDEDAREASOLID").iter().filter(|l| attributes(l)[0] == format!("#{shared}")).count();
        assert_eq!(swept, 2, "both bodies sweep the type's profile");
        // The material is in the set, so a beam has no other: one for the type, one for each cardinal point's usage.
        assert_eq!(of_kind(&f, "IFCRELASSOCIATESMATERIAL").len(), 3);
        assert_eq!(data(&f), data(&export(&s.model)), "the same on every export");
    }

    #[test]
    fn a_beam_type_with_no_material_gives_its_profile_none_and_a_round_one_a_circle() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "beam", "name": "Plain", "width": 120, "depth": 300}));
        run(&mut s, "beam", json!({"points": [[0, 0], [4000, 0]], "type": "Plain", "offset": 3000, "justify": "centre"}));
        run(&mut s, "type", json!({"category": "beam", "name": "Tube 160", "width": 160, "round": true, "material": "Metal"}));
        run(&mut s, "beam", json!({"points": [[0, 2000], [4000, 2000]], "type": "Tube 160", "offset": 3000}));
        let f = export(&s.model);
        dangling(&f);
        let kinds = of_kind(&f, "IFCBEAMTYPE");
        assert_eq!(kinds.len(), 2);
        let by_name = |name: &str| *kinds.iter().find(|k| line(&f, **k).contains(&format!("'{name}'"))).unwrap();
        let (_, profile, material) = section_of(&f, by_name("Plain"));
        assert_eq!(material, "", "no material, no IfcMaterial");
        assert!(attributes(&profile)[3] == "120." && attributes(&profile)[4] == "300.", "{profile}");
        // A round section is a circle of half its diameter, as its body is.
        let (_, tube, material) = section_of(&f, by_name("Tube 160"));
        assert!(tube.contains("=IFCCIRCLEPROFILEDEF(.AREA."), "{tube}");
        assert_eq!(attributes(&tube)[3], "80.", "{tube}");
        assert!(material.contains("=IFCMATERIAL('Metal'"), "{material}");
        // Centred on the line it was drawn at is 5.
        let plain = of_kind(&f, "IFCBEAM").into_iter().find(|b| occurrences_of(&f, by_name("Plain")).contains(b)).unwrap();
        assert_eq!(usage_of(&f, plain).1, "5");
    }

    #[test]
    fn a_columns_type_holds_a_circle_of_its_diameter_or_a_rectangle_and_its_columns_use_it() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "structural_column", json!({"at": [0, 0], "type": "Concrete Round 400"}));
        run(&mut s, "structural_column", json!({"at": [3000, 0], "type": "Concrete Round 400"}));
        run(&mut s, "structural_column", json!({"at": [6000, 0], "type": "Concrete 200 x 500"}));
        run(&mut s, "column", json!({"at": [9000, 0]}));
        let f = export(&s.model);
        dangling(&f);
        let types = of_kind(&f, "IFCCOLUMNTYPE");
        assert_eq!(types.len(), 3, "the round, the 200 by 500 and the default column");
        let mut circles = 0;
        for kind in &types {
            let (set, profile, material) = section_of(&f, *kind);
            assert_eq!(material, "", "a column's type has no material");
            // Every column of the type uses its set, centred: the mid-depth centre, 5.
            for column in occurrences_of(&f, *kind) {
                assert_eq!(usage_of(&f, column), (set, "5".to_string()));
            }
            if profile.contains("=IFCCIRCLEPROFILEDEF(") {
                circles += 1;
                // 400 across: a radius of 200, for both columns of that type.
                assert_eq!(attributes(&profile)[3], "200.", "{profile}");
                assert_eq!(occurrences_of(&f, *kind).len(), 2);
            }
        }
        assert_eq!(circles, 1);
        assert!(entities(&f, "IFCRECTANGLEPROFILEDEF").iter().any(|r| attributes(r)[3] == "200." && attributes(r)[4] == "500."));
        // Three usages: the two round columns share one, all five columns were related once.
        assert_eq!(of_kind(&f, "IFCMATERIALPROFILESETUSAGE").len(), 3);
    }

    #[test]
    fn a_pad_footings_type_has_a_profile_set_and_a_strip_footing_or_a_pipe_has_none() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "footing", json!({"at": [0, 0]}));
        run(&mut s, "strip_footing", json!({"points": [[0, 3000], [4000, 3000]]}));
        run(&mut s, "pipe", json!({"points": [[0, 6000], [4000, 6000]], "offset": 500}));
        let f = export(&s.model);
        dangling(&f);
        let kind = of_kind(&f, "IFCFOOTINGTYPE");
        assert_eq!(kind.len(), 1, "the pad's type; the strip footing has none");
        let (set, profile, _) = section_of(&f, kind[0]);
        assert_eq!(of_kind(&f, "IFCMATERIALPROFILESET"), [set]);
        let pad = s.model.types.footing.values().next().unwrap();
        assert!(profile.contains("=IFCRECTANGLEPROFILEDEF("), "{profile}");
        assert_eq!(attributes(&profile)[3..5], [real(pad.width), real(pad.depth)]);
        let footing = occurrences_of(&f, kind[0]);
        assert_eq!(usage_of(&f, footing[0]), (set, "5".to_string()));
        // A strip footing and a pipe keep the plain material they have.
        for class in ["IFCFOOTING", "IFCPIPESEGMENT"] {
            let plain: Vec<String> =
                of_kind(&f, class).into_iter().filter(|e| !footing.contains(e)).map(|e| line(&f, material_of(&f, e))).collect();
            assert_eq!(plain.len(), 1, "{class}");
            assert!(plain[0].contains("=IFCMATERIAL("), "{}", plain[0]);
        }
    }

    #[test]
    fn types_of_one_name_and_two_sections_stay_two_types_each_with_its_own_set_and_global_ids() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        // The architectural and the structural column categories each have their own types; both may call one "C 300".
        run(&mut s, "type", json!({"category": "column", "name": "C 300", "width": 300, "depth": 300}));
        run(&mut s, "type", json!({"category": "structuralcolumn", "name": "C 300", "width": 250, "depth": 600}));
        run(&mut s, "column", json!({"at": [0, 0], "type": "C 300"}));
        run(&mut s, "structural_column", json!({"at": [3000, 0], "type": "C 300"}));
        let f = export(&s.model);
        dangling(&f);
        let kinds = of_kind(&f, "IFCCOLUMNTYPE");
        assert_eq!(kinds.len(), 2, "two sections, two types");
        let mut sections: Vec<(String, String)> = kinds
            .iter()
            .map(|k| {
                let (_, profile, _) = section_of(&f, *k);
                (attributes(&profile)[3].clone(), attributes(&profile)[4].clone())
            })
            .collect();
        sections.sort();
        assert_eq!(sections, [("250.".to_string(), "600.".to_string()), ("300.".to_string(), "300.".to_string())]);
        // No two entities of the file share a GlobalId.
        let mut ids = BTreeSet::new();
        for l in f.lines().filter(|l| l.contains("=IFCREL") || l.contains("TYPE(") || l.contains("=IFCCOLUMN(")) {
            let first = attributes(l).swap_remove(0);
            if first.len() == 24 && first.starts_with('\'') {
                assert!(ids.insert(first.clone()), "GlobalId {first} is written twice: {l}");
            }
        }
    }

    #[test]
    fn every_type_object_of_the_sample_house_relates_occurrences_of_its_class_once() {
        let f = sample_ifc();
        dangling(&f);
        let type_classes: BTreeSet<String> = f
            .lines()
            .filter_map(|l| {
                let class = l.split_once('=')?.1.split_once('(')?.0;
                (class.starts_with("IFC") && !class.starts_with("IFCREL") && class.ends_with("TYPE")).then(|| class.to_string())
            })
            .collect();
        let expected = ["IFCCOVERINGTYPE", "IFCDOORTYPE", "IFCFURNITURETYPE", "IFCROOFTYPE", "IFCSLABTYPE", "IFCWALLTYPE", "IFCWINDOWTYPE"];
        assert_eq!(type_classes, expected.map(str::to_string).into_iter().collect::<BTreeSet<_>>());
        let mut listed = BTreeSet::new();
        for class in &type_classes {
            let occurrence = class.strip_suffix("TYPE").unwrap();
            let of_class = of_kind(&f, occurrence);
            for t in of_kind(&f, class) {
                for o in occurrences_of(&f, t) {
                    assert!(of_class.contains(&o), "#{o} is listed by {class} but is not a {occurrence}");
                    assert!(listed.insert(o), "#{o} is related to more than one type");
                }
            }
            // Attributes IFC4 gives the type: thirteen for a door's or a window's, eleven for a furniture's, else ten.
            let count = match class.as_str() {
                "IFCDOORTYPE" | "IFCWINDOWTYPE" => 13,
                "IFCFURNITURETYPE" => 11,
                _ => 10,
            };
            for line in entities(&f, class) {
                assert_eq!(attributes(&line).len(), count, "{line}");
            }
        }
    }

    #[test]
    fn an_attached_column_is_written_and_read_back_where_it_stands() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        let column = run(&mut s, "structural_column", json!({"at": [2000, 2000]}))["id"].as_u64().unwrap();
        let level = s.model.elements.get(column).and_then(Element::column).map(|c| s.model.elevation(c.level)).unwrap();
        let boundary = [[0, 0], [8000, 0], [8000, 6000], [0, 6000]];
        // A floor whose top is 500 over the column's level: the column attached to it stands on it.
        let floor = run(&mut s, "floor", json!({"boundary": boundary, "offset": 500}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": column, "attach_base": floor}));
        let span = |m: &crate::model::Model, id: Id| m.column_span(m.elements.get(id).unwrap());
        let (bottom, top) = span(&s.model, column);
        assert!((bottom - (level + 500.0)).abs() < 1e-6, "stands on the floor: {bottom}");
        let read = crate::import::ifc(export(&s.model).as_bytes(), "x").unwrap().model;
        let back: Vec<Id> = read.elements.iter().filter(|(_, e)| matches!(e, Element::StructuralColumn(_))).map(|(id, _)| *id).collect();
        assert_eq!(back.len(), 1);
        let (low, high) = span(&read, back[0]);
        assert!((low - bottom).abs() < 0.01 && (high - top).abs() < 0.01, "{low} to {high}, written {bottom} to {top}");
    }

    #[test]
    fn a_structural_elements_common_set_holds_both_what_it_carries_and_its_status() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        let col = run(&mut s, "structural_column", json!({"at": [0, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": col, "params": {"Phase Created": "New Construction"}}));
        let f = export(&s.model);
        let ent = of_kind(&f, "IFCCOLUMN")[0];
        assert_eq!(
            set_of(&f, ent, "Pset_ColumnCommon"),
            ["IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$)", "IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('NEW')),$)"],
            "one set, not two of the same name"
        );
        assert_eq!(f.matches("'Pset_ColumnCommon'").count(), 1);
        dangling(&f);
    }

    #[test]
    fn wall_load_bearing_round_trips_as_a_yes_no_property() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        let walls = house(&mut s);
        run(
            &mut s,
            "parameter",
            json!({"name": "LoadBearing", "kind": "yesno", "categories": ["wall", "floor"],
                "sets": {"wall": "Pset_WallCommon", "floor": "Pset_SlabCommon"}}),
        );
        run(
            &mut s,
            "parameter",
            json!({"name": "IsExternal", "kind": "yesno", "categories": ["wall"],
                "sets": {"wall": "Pset_WallCommon"}}),
        );
        run(&mut s, "modify", json!({"id": walls[0], "params": {"LoadBearing": true, "IsExternal": true}}));
        run(&mut s, "modify", json!({"id": walls[1], "params": {"LoadBearing": false}}));

        let check = |f: &str| {
            let output = of_kind(f, "IFCWALL");
            assert_eq!(output.len(), 4);
            let mut counts = [0; 2];
            for ent in output {
                let props = set_of(f, ent, "Pset_WallCommon");
                for (i, value) in [".T.", ".F."].iter().enumerate() {
                    if props.contains(&format!("IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN({value}),$)")) {
                        counts[i] += 1;
                        if i == 0 {
                            assert!(props.contains(&"IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$)".to_string()));
                        }
                    }
                }
            }
            assert_eq!(counts, [1, 1]);
            assert_eq!(f.matches("'Pset_WallCommon'").count(), 2);
            dangling(f);
        };
        let f = export(&s.model);
        check(&f);
        let imported = crate::import::ifc(f.as_bytes(), "LoadBearing").unwrap();
        assert_eq!(imported.model.parameters["LoadBearing"].kind, ParameterKind::YesNo);
        assert_eq!(imported.model.parameters["LoadBearing"].sets["wall"], "Pset_WallCommon");
        check(&export(&imported.model));
    }

    #[test]
    fn a_project_with_no_phasing_gives_no_status() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "structural_column", json!({"at": [0, 0]}));
        let f = export(&s.model);
        assert!(!f.contains("'Status'"), "all of it is new work: nothing to say");
        assert!(!f.contains("'Pset_WallCommon'"));
        assert_eq!(
            set_of(&f, of_kind(&f, "IFCCOLUMN")[0], "Pset_ColumnCommon"),
            ["IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$)"]
        );
    }

    #[test]
    fn a_projects_own_phase_filters_and_overrides_go_out_as_text_on_the_project() {
        use crate::graphics::testing::run;
        let filter = json!({"name": "Renovation", "new": "overridden", "existing": "by-category", "demolished": "not-displayed", "temporary": "not-displayed"});
        let overrides = json!({"overrides": {"new": {"cut": {"color": [0, 0, 200]}}}});
        // No element holds a value: the project's own filters, its own overrides, or both, are what it says.
        for (filters, own, says) in [
            (false, true, vec!["Phases", "Phase Overrides"]),
            (true, false, vec!["Phases", "Phase Filters"]),
            (true, true, vec!["Phases", "Phase Filters", "Phase Overrides"]),
        ] {
            let mut s = Session::new();
            if filters {
                run(&mut s, "phase_filter", filter.clone());
            }
            if own {
                run(&mut s, "phase", overrides.clone());
            }
            let f = export(&s.model);
            let project = phasing_of(&f, of_kind(&f, "IFCPROJECT")[0]);
            let names: Vec<&str> = project.iter().map(|p| p.split('\'').nth(1).unwrap()).collect();
            assert_eq!(names, says);
            if let Some(p) = project.iter().find(|p| p.contains("'Phase Filters'")) {
                assert!(p.contains(
                    r#""Renovation":{"new":"overridden","existing":"by-category","demolished":"not-displayed","temporary":"not-displayed"}"#
                ));
                assert!(p.contains(r#""Show All":"#), "all of them, the usual ones too");
            }
            if let Some(p) = project.iter().find(|p| p.contains("'Phase Overrides'")) {
                // The cut's own colour, beside the red a new project draws new work in.
                assert!(p.contains(r#""new":{"projection":{"color":[200,40,30]},"cut":{"color":[0,0,200]}}"#), "{p}");
            }
            dangling(&f);
        }
    }

    #[test]
    fn the_phases_are_listed_when_an_element_holds_one_or_the_project_has_phases_of_its_own() {
        use crate::graphics::testing::{house, run};
        let on_project = |s: &Session| {
            let f = export(&s.model);
            phasing_of(&f, of_kind(&f, "IFCPROJECT")[0])
        };
        // Only its phases: its filters, overrides and sets are the usual ones, or none.
        let mut s = Session::new();
        let walls = house(&mut s);
        assert_eq!(on_project(&s), Vec::<String>::new());
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Created": "New Construction"}}));
        assert_eq!(
            on_project(&s),
            ["IFCPROPERTYLISTVALUE('Phases',$,(IFCTEXT('Existing'),IFCTEXT('Demolition'),IFCTEXT('New Construction')),$)"]
        );
        // A phase of its own, with nothing in it yet.
        let mut t = Session::new();
        run(&mut t, "phase", json!({"name": "Landscape"}));
        assert_eq!(
            on_project(&t),
            [
                "IFCPROPERTYLISTVALUE('Phases',$,(IFCTEXT('Existing'),IFCTEXT('Demolition'),IFCTEXT('New Construction'),IFCTEXT('Landscape')),$)"
            ]
        );
    }

    #[test]
    fn a_project_in_another_language_that_uses_no_phasing_says_nothing_of_it() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        run(&mut s, "new", json!({"language": "pt"}));
        let walls = house(&mut s);
        assert!(!export(&s.model).contains(PHASING), "its phases and filters are its language's, as a new project has them");
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Phase Created": "Nova construção"}}));
        let f = export(&s.model);
        let project = phasing_of(&f, of_kind(&f, "IFCPROJECT")[0]);
        let names: Vec<&str> = project.iter().map(|p| p.split('\'').nth(1).unwrap()).collect();
        // What a project read from IFC starts with is in English, so its filters go too, or they'd come back in English.
        assert_eq!(names, ["Phases", "Phase Filters"]);
        assert_eq!(
            project[0],
            r"IFCPROPERTYLISTVALUE('Phases',$,(IFCTEXT('Existente'),IFCTEXT('Demoli\X2\00E7\X0\\X2\00E3\X0\o'),IFCTEXT('Nova constru\X2\00E7\X0\\X2\00E3\X0\o')),$)"
        );
    }

    #[test]
    fn a_project_that_uses_no_phasing_says_nothing_of_it() {
        use crate::graphics::testing::{house, run};
        assert!(!sample_ifc().contains(PHASING), "the sample doesn't use phases, so its file has no set for them");
        // A phase named, which is no new value, or a view that shows one, doesn't count as using them.
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "graphics", json!({"view": 100000, "phase": "Existing", "phase_filter": "Show New"}));
        assert!(!export(&s.model).contains(PHASING));
        // An option set does.
        run(&mut s, "option", json!({"set": "Facade", "options": ["Brick", "Glass"]}));
        assert_eq!(export(&s.model).matches(&format!("'{PHASING}'")).count(), 1);
    }

    /// The quantities of set `name` of entity `#ent`, by their names; none when it has no such set.
    fn quantities_of(f: &str, ent: u64, name: &str) -> BTreeMap<String, f64> {
        let body = |n: &str| -> String {
            let line = f.lines().find(|l| l.starts_with(&format!("#{n}="))).unwrap_or_else(|| panic!("no #{n}"));
            line.split_once('=').unwrap().1.trim_end_matches(';').to_string()
        };
        for rel in f.lines().filter(|l| l.contains("=IFCRELDEFINESBYPROPERTIES(")) {
            let (related, set) = rel.split_once("$,$,$,(").unwrap().1.split_once("),#").unwrap();
            if !related.split(',').any(|r| r == format!("#{ent}")) {
                continue;
            }
            let set = body(set.trim_end_matches(';').trim_end_matches(')'));
            if !set.starts_with("IFCELEMENTQUANTITY(") || !set.contains(&format!("'{name}'")) {
                continue;
            }
            let qs = set.rsplit_once(",(").unwrap().1.trim_end_matches(')');
            return qs
                .split(',')
                .map(|q| {
                    // `IFCQUANTITYAREA('NetSideArea',$,$,12.5,$)`
                    let q = body(q.trim_start_matches('#'));
                    let fields: Vec<&str> = q.split_once('(').unwrap().1.split(',').collect();
                    (fields[0].trim_matches('\'').to_string(), fields[3].parse().unwrap())
                })
                .collect();
        }
        BTreeMap::new()
    }

    #[test]
    fn walls_slabs_doors_and_windows_carry_their_base_quantities() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        let walls = house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        let window = run(&mut s, "window", json!({"at": [4000, 0]}))["id"].as_u64().unwrap();
        run(
            &mut s,
            "floor",
            json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "openings": [[[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]]}),
        );
        let f = export(&s.model);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6 * b.abs().max(1.0);
        let (m, wall) = (&s.model, walls[0]);
        let Some(Element::Wall(wl)) = m.elements.get(wall) else { panic!("no wall") };
        let (height, thick) = (m.top_z(wl) - m.base_z(wl), m.thickness(wl));
        let size = |id: u64| m.opening_type(m.elements.get(id).unwrap()).unwrap();
        let (d, wn) = (size(door), size(window));
        let sill = match m.elements.get(window) {
            Some(Element::Window(o)) => o.sill,
            _ => panic!("no window"),
        };
        let q = quantities_of(&f, of_kind(&f, "IFCWALL")[0], "Qto_WallBaseQuantities");
        let gross = 8000.0 * height / 1e6;
        let cut = (d.width * d.height + wn.width * wn.height.min(height - sill)) / 1e6;
        assert!(near(q["Length"], 8000.0) && near(q["Width"], thick) && near(q["Height"], height), "{q:?}");
        assert!(near(q["GrossSideArea"], gross), "{q:?}");
        assert!(near(q["NetSideArea"], gross - cut), "less the door and the window: {q:?}");
        assert!(near(q["NetVolume"], (gross - cut) * thick / 1e3), "{q:?}");
        // A wall with nothing in it: net is gross.
        let q = quantities_of(&f, of_kind(&f, "IFCWALL")[1], "Qto_WallBaseQuantities");
        assert!(near(q["NetSideArea"], q["GrossSideArea"]), "{q:?}");
        let q = quantities_of(&f, of_kind(&f, "IFCDOOR")[0], "Qto_DoorBaseQuantities");
        assert!(near(q["Width"], d.width) && near(q["Height"], d.height) && near(q["Area"], d.width * d.height / 1e6), "{q:?}");
        assert!(near(q["Perimeter"], 2.0 * (d.width + d.height)), "{q:?}");
        let q = quantities_of(&f, of_kind(&f, "IFCWINDOW")[0], "Qto_WindowBaseQuantities");
        assert!(near(q["Area"], wn.width * wn.height / 1e6), "{q:?}");
        let slab = *of_kind(&f, "IFCSLAB").last().unwrap();
        let q = quantities_of(&f, slab, "Qto_SlabBaseQuantities");
        assert!(near(q["GrossArea"], 48.0) && near(q["NetArea"], 47.0) && near(q["Perimeter"], 28000.0), "{q:?}");
        assert!(near(q["NetVolume"], 47.0 * q["Width"] / 1e3), "{q:?}");
        dangling(&f);
    }

    #[test]
    fn an_attached_wall_of_no_known_thickness_has_no_side_areas() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        let walls = house(&mut s);
        let roof = run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "overhang": 0}));
        run(&mut s, "modify", json!({"id": walls[0], "attach_top": roof["id"]}));
        // A wall whose type the project doesn't have, as a file can hold: its thickness is 0, and its side is no volume over it.
        let mut m = (*s.model).clone();
        let Some(Element::Wall(wl)) = m.elements.get_mut(walls[0]) else { panic!("no wall") };
        wl.type_name = "No Such Type".into();
        let wl = wl.clone();
        assert_eq!(m.thickness(&wl), 0.0);
        let q = wall_quantities(&m, walls[0], &wl);
        assert!(q.iter().all(|(_, _, v)| v.is_finite()), "{q:?}");
        let names: Vec<&str> = q.iter().map(|(n, _, _)| *n).collect();
        assert!(!names.contains(&"GrossSideArea") && !names.contains(&"NetSideArea"), "{names:?}");
        assert!(names.contains(&"GrossVolume") && names.contains(&"NetVolume"), "{names:?}");
    }

    #[test]
    fn a_roof_whose_faces_fail_has_no_area_quantities() {
        use crate::graphics::testing::{house, run};
        let mut s = Session::new();
        house(&mut s);
        let roof = run(&mut s, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30, "overhang": 0}));
        let id = roof["id"].as_u64().unwrap();
        // A gable edge the footprint doesn't have, as a file can hold: its faces can't be found, so no area is known.
        let mut m = (*s.model).clone();
        let Some(Element::Roof(r)) = m.elements.get_mut(id) else { panic!("no roof") };
        r.gables = vec![99];
        let r = r.clone();
        assert!(m.roof_faces(&r).is_err());
        let f = export(&m);
        let ent = of_kind(&f, "IFCROOF")[0];
        assert_eq!(quantities_of(&f, ent, "Qto_RoofBaseQuantities"), BTreeMap::new(), "no zeros written as if measured");
        // The same roof as drawn has them.
        let f = export(&s.model);
        let q = quantities_of(&f, of_kind(&f, "IFCROOF")[0], "Qto_RoofBaseQuantities");
        assert!(q["GrossArea"] > q["ProjectedArea"] && q["ProjectedArea"] > 0.0, "{q:?}");
    }

    /// Every closed shell in `f` is closed: each edge of its faces, from one point to the next round a bound, is run once
    /// each way, so the shell has no gap and its faces turn one way.
    fn closed(f: &str) {
        let bodies: BTreeMap<u64, &str> = f
            .lines()
            .filter(|l| l.starts_with('#'))
            .filter_map(|l| {
                let (head, body) = l.split_once('=')?;
                Some((head[1..].parse().ok()?, body.trim_end_matches(';')))
            })
            .collect();
        let list = |body: &str| -> Vec<u64> {
            let inner = body.split_once("((").map_or("", |(_, r)| r.split("))").next().unwrap_or(""));
            inner.split(',').filter_map(|r| r.trim().trim_start_matches('#').parse().ok()).collect()
        };
        let shells: Vec<&str> = bodies.values().copied().filter(|b| b.starts_with("IFCCLOSEDSHELL(")).collect();
        assert!(!shells.is_empty(), "no closed shell");
        for shell in shells {
            let mut edges: BTreeMap<(u64, u64), usize> = BTreeMap::new();
            for face in list(shell) {
                for bound in list(bodies[&face]) {
                    let b = bodies[&bound];
                    assert!(b.ends_with(",.T.)"), "{b}");
                    let lp: u64 = b.split_once("(#").unwrap().1.split(',').next().unwrap().parse().unwrap();
                    let pts = list(bodies[&lp]);
                    for (a, z) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                        *edges.entry((*a, *z)).or_default() += 1;
                    }
                }
            }
            for (&(a, z), &n) in &edges {
                assert_eq!(n, 1, "edge #{a} to #{z} run {n} times");
                assert!(edges.contains_key(&(z, a)), "edge #{a} to #{z} has no face the other side: {shell}");
            }
        }
    }

    #[test]
    fn a_shaped_slab_is_one_closed_brep_and_sloped_and_shaped_slabs_give_their_volumes() {
        use crate::graphics::testing::run;
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6 * b.abs().max(1.0);
        let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let mut s = Session::new();
        let f = run(&mut s, "floor", json!({"boundary": boundary, "openings": [[[1000, 1000], [2000, 1000], [2000, 2000], [1000, 2000]]]}))
            ["id"]
            .as_u64()
            .unwrap();
        let shape = json!({"id": f, "points": [{"at": [5000, 3000], "z": -30}], "lines": [{"a": [5000, 3000], "b": [8000, 6000]}]});
        run(&mut s, "edit_shape", shape);
        let text = export(&s.model);
        // One solid: its top's planes, the same planes under them, and its sides round its outline and its opening.
        assert_eq!(of_kind(&text, "IFCFACETEDBREP").len(), 1, "one solid for the slab");
        closed(&text);
        dangling(&text);
        let q = quantities_of(&text, *of_kind(&text, "IFCSLAB").last().unwrap(), "Qto_SlabBaseQuantities");
        let depth = q["Width"];
        assert!(depth > 0.0 && near(q["NetVolume"], 47.0 * depth / 1e3) && near(q["GrossVolume"], 48.0 * depth / 1e3), "{q:?}");
        // A sloped slab: its plan area through its depth plumb.
        let mut s = Session::new();
        run(&mut s, "floor", json!({"boundary": boundary, "slope": 10, "arrow": [[0, 0], [8000, 0]]}));
        let text = export(&s.model);
        let q = quantities_of(&text, *of_kind(&text, "IFCSLAB").last().unwrap(), "Qto_SlabBaseQuantities");
        let plumb = q["Width"];
        assert!(near(q["NetVolume"], 48.0 * plumb / 1e3) && near(q["GrossVolume"], 48.0 * plumb / 1e3), "{q:?}");
    }

    #[test]
    fn a_shaped_slab_over_a_variable_layer_has_a_level_underside_in_ifc() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        let layers = json!([{"function": "finish", "thickness": 10}, {"function": "substrate", "thickness": 60, "variable": true}, {"thickness": 200}]);
        run(&mut s, "type", json!({"category": "floor", "name": "Terrace", "layers": layers}));
        let boundary = json!([[0, 0], [8000, 0], [8000, 6000], [0, 6000]]);
        let f = run(&mut s, "floor", json!({"boundary": boundary, "type": "Terrace"}))["id"].as_u64().unwrap();
        run(&mut s, "edit_shape", json!({"id": f, "points": [{"at": [4000, 3000], "z": -30}]}));
        let text = export(&s.model);
        closed(&text);
        // 48 m² of 270 mm less the pyramid the drain takes out of its top: 48 m² by 30 mm over 3.
        let q = quantities_of(&text, *of_kind(&text, "IFCSLAB").last().unwrap(), "Qto_SlabBaseQuantities");
        let want = 48.0 * 0.270 - 48.0 * 0.030 / 3.0;
        assert!((q["NetVolume"] - want).abs() < 1e-6 && (q["GrossVolume"] - want).abs() < 1e-6, "{q:?}");
        // Every corner of its underside is at -270 mm.
        assert!(text.contains("IFCCARTESIANPOINT((0.,0.,-270.))") && !text.contains("IFCCARTESIANPOINT((4000.,3000.,-300.))"));
    }

    /// A board with a circuit of two luminaires, as `schema` writes it.
    fn board_in(schema: Schema) -> String {
        use crate::circuit_tests::{board, lamps, make};
        let mut s = Session::new();
        let (b, d) = (board(&mut s), lamps(&mut s, 2));
        make(&mut s, json!({"devices": d, "panel": b, "name": "Lighting", "rating": 10}));
        export_as(&s.model, Origin::Internal, schema)
    }

    /// The entities of class `class` in `file`: their numbers and their attributes as written.
    fn attributes_of(file: &str, class: &str) -> Vec<(u64, Vec<String>)> {
        let found = file.lines().filter_map(|line| {
            let (number, rest) = line.strip_prefix('#')?.split_once('=')?;
            let (name, args) = v2x3::split(rest.trim_end_matches(';'))?;
            (name == class).then(|| (number.parse().unwrap(), args.into_iter().map(str::to_string).collect()))
        });
        found.collect()
    }

    #[test]
    fn a_board_is_ifc4x3_s_distribution_board_and_ifc4_s_electric_one() {
        // IFC4.3 deprecates IfcElectricDistributionBoard for IfcDistributionBoard, of the same attributes.
        let file = board_in(Schema::Ifc4x3);
        let boards = attributes_of(&file, "IFCDISTRIBUTIONBOARD");
        assert_eq!(boards.len(), 1, "one board");
        assert_eq!((boards[0].1.len(), boards[0].1[8].as_str()), (9, ".DISTRIBUTIONBOARD."));
        let types = attributes_of(&file, "IFCDISTRIBUTIONBOARDTYPE");
        assert_eq!(types.len(), 1, "its type object");
        assert_eq!(types[0].1.len(), 10, "{:?}", types[0].1);
        assert!(!file.contains("IFCELECTRICDISTRIBUTIONBOARD"), "the class IFC4.3 has deprecated is not written");
        // IFC4 has no other class for a board; but for the class, the two versions write a board and its type alike.
        let file = board_in(Schema::Ifc4);
        let (older, older_types) =
            (attributes_of(&file, "IFCELECTRICDISTRIBUTIONBOARD"), attributes_of(&file, "IFCELECTRICDISTRIBUTIONBOARDTYPE"));
        assert_eq!((older.len(), older_types.len()), (1, 1));
        assert_eq!((&older[0].1[2..], &older_types[0].1[2..]), (&boards[0].1[2..], &types[0].1[2..]));
        assert!(!file.contains("IFCDISTRIBUTIONBOARD("));
    }

    #[test]
    fn a_board_is_ifc2x3_s_distribution_point_with_a_type_object() {
        let file = board_in(Schema::Ifc2x3);
        let boards = attributes_of(&file, "IFCELECTRICDISTRIBUTIONPOINT");
        assert_eq!(boards.len(), 1, "one board");
        let (number, board) = &boards[0];
        assert_eq!(board.len(), 10, "{board:?}");
        assert!(board[1].starts_with('#'), "its owner history: {board:?}");
        assert_eq!((board[8].as_str(), board[9].as_str()), (".DISTRIBUTIONBOARD.", "$"), "its function");
        // IFC2x3 has no board type: its type object is a distribution element type, and the board is typed by it.
        let types = attributes_of(&file, "IFCDISTRIBUTIONELEMENTTYPE");
        assert_eq!(types.len(), 1, "one type object");
        assert_eq!(types[0].1.len(), 9, "{:?}", types[0].1);
        assert!(types[0].1[1].starts_with('#') && types[0].1[2].contains("Distribution Board"), "{:?}", types[0].1);
        let typed = attributes_of(&file, "IFCRELDEFINESBYTYPE");
        let defines = typed.iter().find(|(_, args)| args[5] == format!("#{}", types[0].0)).expect("a type relation");
        assert_eq!(defines.1[4], format!("(#{number})"));
        assert!(!file.contains("IFCELECTRICDISTRIBUTIONBOARD"), "no IFC4 class in an IFC2x3 file");
        // The breaker is still a flow controller there; the board is not.
        let controllers = attributes_of(&file, "IFCFLOWCONTROLLER");
        assert!(controllers.iter().all(|(_, args)| !args[2].contains("Distribution Board")), "{controllers:?}");
    }

    #[test]
    fn the_device_set_s_current_and_voltage_have_ifc2x3_s_names_there() {
        let old = board_in(Schema::Ifc2x3);
        assert!(old.contains("IFCPROPERTYSINGLEVALUE('NominalCurrent',$,IFCELECTRICCURRENTMEASURE(10.),$)"), "the breaker's");
        assert!(old.contains("IFCPROPERTYSINGLEVALUE('NominalVoltage',$,IFCELECTRICVOLTAGEMEASURE("), "a luminaire's");
        assert!(!old.contains("'RatedCurrent'") && !old.contains("'RatedVoltage'"));
        for schema in [Schema::Ifc4, Schema::Ifc4x3] {
            let new = board_in(schema);
            assert!(new.contains("'RatedCurrent'") && new.contains("'RatedVoltage'"), "{schema:?}");
            assert!(!new.contains("'NominalCurrent'") && !new.contains("'NominalVoltage'"), "{schema:?}");
        }
    }

    #[test]
    fn a_pipe_a_duct_a_conduit_a_tray_and_a_wire_carry_their_segment_s_base_quantities() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        // A section of the test's own each: a pipe and a conduit 100 across, a duct and a tray 100 by 60, each 6 m long.
        for (category, round) in [("pipe", true), ("duct", false), ("conduit", true), ("cabletray", false)] {
            run(&mut s, "type", json!({"category": category, "name": "Measured", "width": 100, "depth": 60, "round": round}));
        }
        run(&mut s, "pipe", json!({"type": "Measured", "points": [[0, 6000], [6000, 6000]], "offset": 500}));
        run(&mut s, "duct", json!({"type": "Measured", "points": [[0, 7000], [6000, 7000]], "offset": 2500}));
        run(&mut s, "conduit", json!({"type": "Measured", "points": [[0, 8000], [6000, 8000]], "offset": 2500}));
        run(&mut s, "cable_tray", json!({"type": "Measured", "points": [[0, 9000], [6000, 9000]], "offset": 2700}));
        run(&mut s, "wire", json!({"points": [[0, 10000], [6000, 10000]], "offset": 2500}));
        let f = export(&s.model);
        dangling(&f);
        let circle = std::f64::consts::PI * 0.1 * 0.1 / 4.0;
        // The one segment of `class` named `name` has exactly `wants` in its set `set`, to the file's millionth.
        let check = |class: &str, name: &str, set: &str, wants: &[(&str, f64)]| {
            let ents: Vec<u64> = of_kind(&f, class).into_iter().filter(|n| attributes(&line(&f, *n))[2] == format!("'{name}'")).collect();
            assert_eq!(ents.len(), 1, "{class} {name}");
            let has = quantities_of(&f, ents[0], set);
            assert_eq!(has.keys().map(String::as_str).collect::<Vec<_>>(), wants.iter().map(|w| w.0).collect::<Vec<_>>(), "{class} {name}");
            for (key, want) in wants {
                assert!((has[*key] - want).abs() < 2e-6, "{class} {name} {key}: {} is not {want}", has[*key]);
            }
        };
        // A pipe and a duct: the whole of the section they are drawn with, and their sides (perimeter by length).
        let pipe = [("GrossCrossSectionArea", circle), ("Length", 6000.0), ("OuterSurfaceArea", std::f64::consts::PI * 0.1 * 6.0)];
        check("IFCPIPESEGMENT", "Measured", "Qto_PipeSegmentBaseQuantities", &pipe);
        let duct = [("GrossCrossSectionArea", 0.006), ("Length", 6000.0), ("OuterSurfaceArea", 1.92)];
        check("IFCDUCTSEGMENT", "Measured", "Qto_DuctSegmentBaseQuantities", &duct);
        // A conduit and a tray, both cable carriers: their section and their length.
        let carriers: Vec<u64> = of_kind(&f, "IFCCABLECARRIERSEGMENT");
        assert_eq!(carriers.len(), 2);
        let mut sections: Vec<f64> = Vec::new();
        for carrier in carriers {
            let has = quantities_of(&f, carrier, "Qto_CableCarrierSegmentBaseQuantities");
            assert_eq!(has.keys().map(String::as_str).collect::<Vec<_>>(), ["CrossSectionArea", "Length"]);
            assert!((has["Length"] - 6000.0).abs() < 2e-6, "{has:?}");
            sections.push(has["CrossSectionArea"]);
        }
        sections.sort_by(f64::total_cmp);
        assert!((sections[0] - 0.006).abs() < 2e-6 && (sections[1] - circle).abs() < 2e-6, "{sections:?}");
        // A wire's section as drawn is not its conductors': its length alone.
        let wires = of_kind(&f, "IFCCABLESEGMENT");
        assert_eq!(wires.len(), 1);
        let has = quantities_of(&f, wires[0], "Qto_CableSegmentBaseQuantities");
        assert_eq!(has.keys().map(String::as_str).collect::<Vec<_>>(), ["Length"]);
        assert!((has["Length"] - 6000.0).abs() < 2e-6, "{has:?}");
    }

    #[test]
    fn a_bar_is_of_its_steel_and_carries_its_length_its_weight_and_its_surface() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        // NBR 6118 has CA-25 plain and CA-60 indented, and any other steel, CA-50, ribbed.
        run(&mut s, "building_code", json!({"discipline": "structural", "set": "nbr-6118"}));
        let steels = [("CA-25", ".PLAIN."), ("CA-50", ".TEXTURED."), ("CA-60", ".TEXTURED.")];
        for (k, (grade, _)) in steels.iter().enumerate() {
            let y = 200 * k;
            run(&mut s, "rebar", json!({"points": [[0, y, 0], [3000, y, 0]], "diameter": 20, "grade": grade}));
        }
        let f = export(&s.model);
        dangling(&f);
        let bars = of_kind(&f, "IFCREINFORCINGBAR");
        assert_eq!(bars.len(), steels.len());
        for (bar, (grade, surface)) in bars.iter().zip(steels) {
            // IFC tells a plain bar from a textured one: a ribbed and an indented one are both textured.
            assert_eq!(attributes(&line(&f, *bar)).last().map(String::as_str), Some(surface), "{grade}");
            // Its material is its steel, by its grade's name.
            let material = line(&f, material_of(&f, *bar));
            assert!(material.contains(&format!("=IFCMATERIAL('{grade}',")), "{grade}: {material}");
            // Its length along its path, and its weight as its schedule has it.
            let has = quantities_of(&f, *bar, "Qto_ReinforcingElementBaseQuantities");
            assert_eq!(has.keys().map(String::as_str).collect::<Vec<_>>(), ["Length", "Weight"], "{grade}");
            assert!((has["Length"] - 3000.0).abs() < 2e-6, "{grade}: {has:?}");
            assert!((has["Weight"] - crate::rebar::weight_kg(20.0, 3000.0)).abs() < 2e-6, "{grade}: {has:?}");
        }
        // Each steel's bars share one relation to their material: here, a bar each.
        assert_eq!(entities(&f, "IFCRELASSOCIATESMATERIAL").len(), steels.len());
    }

    #[test]
    fn a_weight_is_in_the_file_s_mass_unit_the_kilogram() {
        let f = export(&Session::new().model);
        let units = of_kind(&f, "IFCSIUNIT");
        let mass: Vec<u64> = units.iter().copied().filter(|n| line(&f, *n).contains("(*,.MASSUNIT.,.KILO.,.GRAM.)")).collect();
        assert_eq!(mass.len(), 1, "one mass unit");
        let assigned = entities(&f, "IFCUNITASSIGNMENT");
        assert_eq!(assigned.len(), 1);
        assert!(assigned[0].contains(&format!("#{})", mass[0])) || assigned[0].contains(&format!("#{},", mass[0])), "{}", assigned[0]);
    }

    #[test]
    fn a_railing_carries_its_length_along_its_axis() {
        use crate::graphics::testing::run;
        let mut s = Session::new();
        run(&mut s, "railing", json!({"path": [[0, 0], [4000, 0], [4000, 3000]]}));
        let f = export(&s.model);
        dangling(&f);
        // The railing itself is written before its parts. A rail is an `IfcRailing` too, and has no length of its own written.
        let railings = of_kind(&f, "IFCRAILING");
        assert!(!railings.is_empty());
        let has = quantities_of(&f, railings[0], "Qto_RailingBaseQuantities");
        assert_eq!(has.keys().map(String::as_str).collect::<Vec<_>>(), ["Length"]);
        assert!((has["Length"] - 7000.0).abs() < 2e-6, "{has:?}");
        assert!(railings[1..].iter().all(|r| quantities_of(&f, *r, "Qto_RailingBaseQuantities").is_empty()), "the railing's alone");
    }
}
