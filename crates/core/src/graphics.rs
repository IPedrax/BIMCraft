//! Visibility and graphics: what a view hides and how it draws the rest, as Revit's
//! Visibility/Graphics does. A view (a level's plan, a section, an elevation or a 3D view) holds
//! [`Graphics`]: overrides by category, by element, and by the project's view filters, each hiding
//! what it matches or drawing it in its own colours, weights and dashes; its lines and fills in
//! projection (what lies below the cut plane, beyond a section's line) apart from those the view
//! cuts. A [`ViewTemplate`] holds the same settings under a name, for views to follow. [`Look`] is
//! what a view's graphics come to for each element: the drawing code asks it what to leave out and
//! how to draw the rest, and it dresses the finished drawing.

use bimcraft_i18n::{msg, ui_msg};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::language::Language;
use crate::model::{Element, Guid, Id, Key, MAX_TEXT, Model, ViewRange};
use crate::pen::{MAX_PEN, Pen};
use crate::render::{Drawing, Part, Prim, Rgb};
use crate::schedule;

#[cfg(test)]
mod category_tests;
#[cfg(test)]
mod fill_tests;
#[cfg(test)]
mod hidden_line_tests;

/// The categories a plan, a section or a 3D view draws, and so may hide and override: those of the
/// model, then those of the annotation. A family component is of its family's category (see [`COMPONENTS`]); `component`, which
/// names them all, is no row of its own (see [`COMPONENT`]).
pub const MODEL: [&str; 74] = [
    "wall",
    "floor",
    "ceiling",
    "soffit",
    "downspout",
    "shaft",
    "mass",
    "toposolid",
    "toposurface",
    "door",
    "window",
    "room",
    "roomseparator",
    "area",
    "arealine",
    "propertyline",
    "column",
    "structuralcolumn",
    "structuralframing",
    "framingsystem",
    "truss",
    "footing",
    "beam",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "cable",
    "curb",
    "irrigationpipe",
    "hardscape",
    "rebar",
    "furniture",
    "casework",
    "plumbing",
    "drain",
    "pipefitting",
    "pipeaccessory",
    "ductfitting",
    "ductaccessory",
    "cabletrayfitting",
    "conduitfitting",
    "equipment",
    "outlet",
    "switch",
    "airterminal",
    "earthing",
    "inspectionbox",
    "lighting",
    "generic",
    "dataoutlet",
    "voiceoutlet",
    "patchpanel",
    "rack",
    "mechanical",
    "specialty",
    "audiovisual",
    "fireprotection",
    "firealarm",
    "entourage",
    "planting",
    "stair",
    "ramp",
    "railing",
    "roof",
    "site",
    "creeper",
    "irrigationsprinkler",
    "irrigationvalve",
    "hanger",
];
/// What every family component is, named as a whole: an override, a view filter, a view template or a schedule that names
/// `component` means every one of [`COMPONENTS`], as it did when they were one row. It is no row of Visibility/Graphics or
/// Object Styles any more, but a file or a command may still say it; a category's own override is laid over it.
pub const COMPONENT: &str = "component";
/// The categories of family components, the names a family's category goes by in a file: one row each in Visibility/Graphics
/// and Object Styles, in [`MODEL`]. A door's or a window's family is placed in a wall as a door or a window, so it has none; a
/// column's or a beam's is of the row the project's own columns and beams have, which `component` doesn't name.
pub const COMPONENTS: [&str; 33] = [
    "furniture",
    "casework",
    "plumbing",
    "drain",
    "pipefitting",
    "pipeaccessory",
    "ductfitting",
    "ductaccessory",
    "cabletrayfitting",
    "conduitfitting",
    "equipment",
    "outlet",
    "switch",
    "airterminal",
    "earthing",
    "inspectionbox",
    "lighting",
    "generic",
    "dataoutlet",
    "voiceoutlet",
    "patchpanel",
    "rack",
    "mechanical",
    "specialty",
    "audiovisual",
    "fireprotection",
    "firealarm",
    "entourage",
    "planting",
    // Revit's Site: what stands on a site (a bench, a bollard), and the project's base points drawn there.
    "site",
    "irrigationsprinkler",
    "irrigationvalve",
    "hanger",
];
/// The categories of annotation a plan, a section or a 3D view draws. `camera` is a camera view's mark on its level's plan
/// (Revit's Cameras), though the view itself is of category `view3d` ([`category_of`] tells them apart). `sectionbox` is the
/// frame of a 3D view's own section box ([`SECTION_BOX`]).
pub const ANNOTATION: [&str; 18] = [
    "dimension",
    "tag",
    "text",
    "line",
    "revisioncloud",
    "region",
    "spot",
    "spotcoordinate",
    "grid",
    "level",
    "section",
    "elevation",
    "camera",
    "circuit",
    "annotation",
    "northarrow",
    "scopebox",
    SECTION_BOX,
];
/// The category of a 3D view's section box as what is drawn of it, its frame and its grips, as Revit's Section Boxes: hidden,
/// the view is cut as before. The box is a setting of its view and no element, so within its view's own graphics the view's
/// id names it ([`is_section_box`]); no other view draws it.
pub const SECTION_BOX: &str = "sectionbox";
/// The point clouds, which views hide and override as Revit's Visibility/Graphics does on a tab of their own: not a model
/// category, so Object Styles has no row for them.
pub const SCANS: [&str; 1] = ["pointcloud"];
/// The CAD imports, which views hide and override on a tab of their own too, as Revit's Imported Categories.
pub const IMPORTED: [&str; 1] = ["cadimport"];

/// The parts of a curtain wall, which Object Styles has a row each for, as Revit's Curtain Panels and Curtain Wall Mullions.
pub const CURTAIN_PARTS: [&str; 2] = ["curtainpanel", "mullion"];

/// A subcategory: a part of a category a view hides, shows and overrides apart from the rest, as Revit's (Rooms >
/// Reference). It is held in a view's graphics by its `key`, as a category is; `off` ones are hidden unless the view shows
/// them. A category hidden hides its subcategories. Some are a kind of element of their own (`roomseparator`), others a
/// part of their category's elements that the drawing code asks after (`roomreference`, the cross at a room's point).
#[derive(Clone, Copy, Debug)]
pub struct Sub {
    pub key: &'static str,
    pub parent: &'static str,
    /// Its name, in English, as Visibility/Graphics lists it under its category.
    pub name: &'static str,
    pub off: bool,
}

/// Every subcategory, under its category. A new one is a row here, and its drawing code asks [`Graphics::hides`] (or the
/// view's [`Look`], for a kind of element).
pub const SUBCATEGORIES: &[Sub] = &[
    Sub { key: "roomreference", parent: "room", name: ui_msg!("Reference"), off: true },
    Sub { key: "roomlabel", parent: "room", name: ui_msg!("Label"), off: false },
    Sub { key: "roomseparator", parent: "room", name: ui_msg!("Room Separation Lines"), off: false },
    Sub { key: "arealine", parent: "area", name: ui_msg!("Area Lines"), off: false },
    // A door's swing and a window's opening lines: the family symbols that name it (`subcategory: "Opening"`), and a door
    // of the project's own type's swing.
    Sub { key: "dooropening", parent: "door", name: ui_msg!("Opening"), off: false },
    Sub { key: "windowopening", parent: "window", name: ui_msg!("Opening"), off: false },
    // A framed wall's studs, plates and headers (`crate::framing`): hidden, its structure layer is drawn as an unframed wall's.
    Sub { key: "framing", parent: "wall", name: ui_msg!("Framing"), off: false },
    // A framed floor's joists, rims, trimmers, headers and blocking (`crate::framing::floor`) in 3D and sections: hidden, its
    // structure layer is drawn as an unframed floor's. In a plan they lie under its top: their outlines, hidden lines, are
    // `floorframingline` (singular, as every key: a trailing s is read as a plural), shown unless a view hides them.
    Sub { key: "floorframing", parent: "floor", name: ui_msg!("Framing"), off: false },
    Sub { key: "floorframingline", parent: "floor", name: ui_msg!("Framing Lines"), off: false },
    // Those lines by kind, as a framing plan's general note tells them apart ("dashed: joists, u.n.o."), each under Framing
    // Lines ([`framing_line_group`]): hidden with it and drawn as it says unless its own row says otherwise.
    Sub { key: "floorjoistline", parent: "floor", name: ui_msg!("Framing Lines: Joists"), off: false },
    Sub { key: "floorbeamline", parent: "floor", name: ui_msg!("Framing Lines: Beams and Headers"), off: false },
    Sub { key: "floorblockingline", parent: "floor", name: ui_msg!("Framing Lines: Blocking"), off: false },
    // A framed roof's rafters, ridge boards, rims, trimmers, headers and blocking (`crate::framing::roof`) in 3D and sections:
    // hidden, its structure layer is drawn as an unframed roof's. In a plan of its level, their outlines, dashed, are
    // `roofframingline`, shown unless a view hides them.
    Sub { key: "roofframing", parent: "roof", name: ui_msg!("Framing"), off: false },
    Sub { key: "roofframingline", parent: "roof", name: ui_msg!("Framing Lines"), off: false },
    Sub { key: "roofrafterline", parent: "roof", name: ui_msg!("Framing Lines: Rafters"), off: false },
    Sub { key: "roofbeamline", parent: "roof", name: ui_msg!("Framing Lines: Beams and Headers"), off: false },
    Sub { key: "roofblockingline", parent: "roof", name: ui_msg!("Framing Lines: Blocking"), off: false },
    // A toposolid's contour lines, by the subcategory its type's Contour Display puts them in, its labels, and the edges of
    // its top's facets: Revit's Folding Lines, hidden unless a view shows them.
    Sub { key: "toposolidprimary", parent: "toposolid", name: ui_msg!("Primary Contours"), off: false },
    Sub { key: "toposolidsecondary", parent: "toposolid", name: ui_msg!("Secondary Contours"), off: false },
    Sub { key: "toposolidlabel", parent: "toposolid", name: ui_msg!("Contour Labels"), off: false },
    Sub { key: "toposolidfolding", parent: "toposolid", name: ui_msg!("Folding Lines"), off: true },
    // A path's centreline, hidden unless a view shows it.
    Sub { key: "toposolidpath", parent: "toposolid", name: ui_msg!("Path Centrelines"), off: true },
    // Where stormwater runs, drawn where a view's `flow` asks: arrows down the slope, the edges water gathers along, and
    // the low points it stays at.
    Sub { key: "toposolidflow", parent: "toposolid", name: ui_msg!("Flow Arrows"), off: false },
    Sub { key: "toposolidvalley", parent: "toposolid", name: ui_msg!("Valleys"), off: false },
    Sub { key: "toposolidsink", parent: "toposolid", name: ui_msg!("Sinks"), off: false },
    // A toposurface's contour lines, every fifth a primary one, and its triangles' edges, hidden unless a view shows them.
    Sub { key: "toposurfaceprimary", parent: "toposurface", name: ui_msg!("Primary Contours"), off: false },
    Sub { key: "toposurfacesecondary", parent: "toposurface", name: ui_msg!("Secondary Contours"), off: false },
    Sub { key: "toposurfacefolding", parent: "toposurface", name: ui_msg!("Triangle Edges"), off: true },
    // A property line's name and area, and what its setbacks and its height limit leave to build on: dashed in plans, a
    // see-through volume in 3D, hidden unless a view shows it.
    Sub { key: "propertylabel", parent: "propertyline", name: ui_msg!("Name and Area"), off: false },
    Sub { key: "propertybuildable", parent: "propertyline", name: ui_msg!("Buildable Area"), off: true },
    // A plant's parts: its canopy's outline in plan, its trunk, and its name beside it.
    Sub { key: "plantingcanopy", parent: "planting", name: ui_msg!("Canopy"), off: false },
    Sub { key: "plantingtrunk", parent: "planting", name: ui_msg!("Trunk"), off: false },
    Sub { key: "plantinglabel", parent: "planting", name: ui_msg!("Plant Labels"), off: false },
    // Creepers, a kind of element of their own ([`crate::site::creeper`]).
    Sub { key: "creeper", parent: "planting", name: ui_msg!("Creepers"), off: false },
    Sub { key: "rooffascia", parent: "roof", name: ui_msg!("Fascias"), off: false },
    Sub { key: "roofgutter", parent: "roof", name: ui_msg!("Gutters"), off: false },
    // The three origins, as Revit's Site has them: hidden unless a view shows them.
    Sub { key: "internalorigin", parent: "site", name: ui_msg!("Internal Origin"), off: true },
    Sub { key: "projectbasepoint", parent: "site", name: ui_msg!("Project Base Point"), off: true },
    Sub { key: "surveypoint", parent: "site", name: ui_msg!("Survey Point"), off: true },
    Sub { key: "stairrun", parent: "stair", name: ui_msg!("Runs"), off: false },
    Sub { key: "stairriser", parent: "stair", name: ui_msg!("Risers"), off: false },
    Sub { key: "stairlanding", parent: "stair", name: ui_msg!("Landings"), off: false },
    Sub { key: "stairsupport", parent: "stair", name: ui_msg!("Stringers and Supports"), off: false },
    Sub { key: "stairfinish", parent: "stair", name: ui_msg!("Finishes"), off: false },
    Sub { key: "stairpath", parent: "stair", name: ui_msg!("Walk Line and Arrow"), off: false },
    Sub { key: "staircutmark", parent: "stair", name: ui_msg!("Cut Marks"), off: false },
    Sub { key: "stairnumber", parent: "stair", name: ui_msg!("Tread Numbers"), off: false },
    Sub { key: "stairheadroom", parent: "stair", name: ui_msg!("Headroom"), off: true },
    // A compound wall's layers of each function ([`WALL_LAYERS`]): hidden, in plans, sections, elevations and 3D the wall is
    // its other layers, so a framing plan can show a wall's studs without its finishes.
    Sub { key: "wallstructure", parent: "wall", name: ui_msg!("Structure"), off: false },
    Sub { key: "wallsubstrate", parent: "wall", name: ui_msg!("Substrate"), off: false },
    Sub { key: "wallthermal", parent: "wall", name: ui_msg!("Thermal"), off: false },
    Sub { key: "wallmembrane", parent: "wall", name: ui_msg!("Membrane"), off: false },
    Sub { key: "wallfinish", parent: "wall", name: ui_msg!("Finish"), off: false },
    Sub { key: "railingrail", parent: "railing", name: ui_msg!("Rails"), off: false },
    Sub { key: "railingpost", parent: "railing", name: ui_msg!("Posts"), off: false },
    Sub { key: "railingbaluster", parent: "railing", name: ui_msg!("Balusters"), off: false },
    Sub { key: "railingpanel", parent: "railing", name: ui_msg!("Panels"), off: false },
    // A sloped pipe's arrow down its fall and its slope in per cent (Revit's Spot Slope on a drain), in plans.
    Sub { key: "pipeslope", parent: "pipe", name: ui_msg!("Slope Arrows"), off: false },
    // A pipe's, duct's, cable tray's or conduit's centre line in plan where it draws both sides, hidden unless a view shows
    // it; the mark of one standing up or down where it leaves the plan (`routing::display`); and a fitting's single-line
    // symbol where its runs are drawn as one line.
    Sub { key: "pipecenterline", parent: "pipe", name: ui_msg!("Center Line"), off: true },
    Sub { key: "piperisedrop", parent: "pipe", name: ui_msg!("Rise / Drop"), off: false },
    Sub { key: "ductcenterline", parent: "duct", name: ui_msg!("Center Line"), off: true },
    Sub { key: "ductrisedrop", parent: "duct", name: ui_msg!("Rise / Drop"), off: false },
    Sub { key: "cabletraycenterline", parent: "cabletray", name: ui_msg!("Center Line"), off: true },
    Sub { key: "cabletrayrisedrop", parent: "cabletray", name: ui_msg!("Rise / Drop"), off: false },
    Sub { key: "conduitcenterline", parent: "conduit", name: ui_msg!("Center Line"), off: true },
    Sub { key: "conduitrisedrop", parent: "conduit", name: ui_msg!("Rise / Drop"), off: false },
    // A drip line, drawn as one dotted line at every detail level.
    Sub { key: "dripline", parent: "irrigationpipe", name: ui_msg!("Drip Line"), off: false },
    // What a sprinkler wets: the edge of its throw, and a hatch over it, hidden unless a view shows it.
    Sub { key: "irrigationthrow", parent: "irrigationsprinkler", name: ui_msg!("Throw"), off: false },
    Sub { key: "irrigationcoverage", parent: "irrigationsprinkler", name: ui_msg!("Coverage"), off: true },
    // The insulation round a pipe or a duct: its lines beside the run in plan, its shell in 3D and in section.
    Sub { key: "pipeinsulation", parent: "pipe", name: ui_msg!("Insulation"), off: false },
    Sub { key: "ductinsulation", parent: "duct", name: ui_msg!("Insulation"), off: false },
    Sub { key: "pipefittingsymbol", parent: "pipefitting", name: ui_msg!("Single-Line Symbols"), off: false },
    Sub { key: "ductfittingsymbol", parent: "ductfitting", name: ui_msg!("Single-Line Symbols"), off: false },
    Sub { key: "cabletrayfittingsymbol", parent: "cabletrayfitting", name: ui_msg!("Single-Line Symbols"), off: false },
    Sub { key: "conduitfittingsymbol", parent: "conduitfitting", name: ui_msg!("Single-Line Symbols"), off: false },
    // The finish round a column's or a beam's core ([`crate::member_finish`]), its type's and its own.
    Sub { key: "columnfinish", parent: "column", name: ui_msg!("Column Finish"), off: false },
    Sub { key: "structuralcolumnfinish", parent: "structuralcolumn", name: ui_msg!("Column Finish"), off: false },
    Sub { key: "beamfinish", parent: "beam", name: ui_msg!("Beam Finish"), off: false },
    Sub { key: "curtainpanel", parent: "wall", name: ui_msg!("Curtain Panels"), off: false },
    Sub { key: "mullion", parent: "wall", name: ui_msg!("Mullions"), off: false },
];

/// Walls' subcategories of their layers' functions, each function's.
pub const WALL_LAYERS: [(crate::model::Function, &str); 5] = [
    (crate::model::Function::Structure, "wallstructure"),
    (crate::model::Function::Substrate, "wallsubstrate"),
    (crate::model::Function::Thermal, "wallthermal"),
    (crate::model::Function::Membrane, "wallmembrane"),
    (crate::model::Function::Finish, "wallfinish"),
];

/// The subcategory the finish round an element of `category` is drawn in; none for one that has none.
pub fn member_finish_key(category: &str) -> Option<&'static str> {
    match category {
        "column" => Some("columnfinish"),
        "structuralcolumn" => Some("structuralcolumnfinish"),
        "beam" => Some("beamfinish"),
        _ => None,
    }
}

/// A stair's subcategories, in the order a part of a stair's solid or its plan names one by (`StairPart as usize`).
pub const STAIR_SUBS: [&str; 9] =
    ["stairrun", "stairriser", "stairlanding", "stairsupport", "stairfinish", "stairpath", "staircutmark", "stairnumber", "stairheadroom"];

/// A railing's subcategories, in the order of its parts' kinds (`RailingPartKind as usize`).
pub const RAILING_SUBS: [&str; 4] = ["railingrail", "railingpost", "railingbaluster", "railingpanel"];

/// The tag a solid of a railing's part of `kind` carries: after a stair's parts' ([`StairPart::tag`]).
pub fn railing_tag(kind: crate::model::RailingPartKind) -> u8 {
    STAIR_SUBS.len() as u8 + 1 + kind as u8
}

/// What a part of a stair is, for its subcategory: the index into [`STAIR_SUBS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StairPart {
    Runs,
    Risers,
    Landings,
    Supports,
    Finishes,
    Path,
    CutMark,
    Numbers,
    Headroom,
}

impl StairPart {
    /// Its subcategory's key.
    pub fn key(self) -> &'static str {
        STAIR_SUBS.get(self as usize).copied().unwrap_or("stair")
    }

    /// The part a solid tagged `tag` is (1 + its index; 0, none).
    pub fn of_tag(tag: u8) -> Option<StairPart> {
        use StairPart::*;
        [Runs, Risers, Landings, Supports, Finishes, Path, CutMark, Numbers, Headroom].get(usize::from(tag).checked_sub(1)?).copied()
    }

    /// The tag a solid of this part carries.
    pub fn tag(self) -> u8 {
        self as u8 + 1
    }
}

/// The subcategory `key` is, if it is one.
pub fn sub(key: &str) -> Option<&'static Sub> {
    SUBCATEGORIES.iter().find(|s| s.key == key)
}

/// The Framing Lines a framing line subcategory by kind is under: hidden with it, and drawn as its row says where the
/// kind's own row says nothing.
pub fn framing_line_group(key: &str) -> Option<&'static str> {
    match key {
        "floorjoistline" | "floorbeamline" | "floorblockingline" => Some("floorframingline"),
        "roofrafterline" | "roofbeamline" | "roofblockingline" => Some("roofframingline"),
        _ => None,
    }
}

/// The subcategory a floor's (`roof` false) or a roof's framing member of `role` draws its plan outline in: its main members
/// (joists, rafters and hip rafters), its beams and headers (headers, trimmers, rims and ridge boards) or its blocking.
pub fn framing_line_of(roof: bool, role: crate::framing::Role) -> &'static str {
    use crate::framing::Role;
    match (roof, role) {
        (false, Role::Joist) => "floorjoistline",
        (true, Role::Rafter) => "roofrafterline",
        (false, Role::Blocking) => "floorblockingline",
        (true, Role::Blocking) => "roofblockingline",
        (false, _) => "floorbeamline",
        (true, _) => "roofbeamline",
    }
}

/// The category subcategory `key` is of: a built-in one's, or a family's ([`crate::subcategory::parent`]).
pub fn parent_of(key: &str) -> Option<&str> {
    sub(key).map(|s| s.parent).or_else(|| crate::subcategory::parent(key))
}

/// The subcategories of category `parent`, in order.
pub fn subcategories(parent: &str) -> impl Iterator<Item = &'static Sub> + '_ {
    SUBCATEGORIES.iter().filter(move |s| s.parent == parent)
}

/// The categories a 3D view hides unless it shows them: rooms, which a 3D view draws, once shown, as see-through solids in
/// the selection's colour (and a selected one whatever it says). Every new 3D view starts with them hidden.
pub const OFF_IN_3D: [&str; 1] = ["room"];

/// Whether `key` is hidden unless a view shows it.
pub fn off_unless_shown(key: &str) -> bool {
    sub(key).is_some_and(|s| s.off)
}

/// The category of family components a family of `category` has, as a row of [`MODEL`]; none for a door's or a window's, which
/// are placed in walls as doors and windows. Every other category is named here, so a new one is a compile error until it is.
pub fn component_category(category: crate::family::Category) -> Option<&'static str> {
    use crate::family::Category as C;
    Some(match category {
        C::Furniture => "furniture",
        C::Casework => "casework",
        C::Plumbing => "plumbing",
        C::Drain => "drain",
        C::PipeFitting => "pipefitting",
        C::PipeAccessory => "pipeaccessory",
        C::DuctFitting => "ductfitting",
        C::DuctAccessory => "ductaccessory",
        C::CableTrayFitting => "cabletrayfitting",
        C::ConduitFitting => "conduitfitting",
        C::Equipment => "equipment",
        C::Outlet => "outlet",
        C::Switch => "switch",
        C::AirTerminal => "airterminal",
        C::Earthing => "earthing",
        C::InspectionBox => "inspectionbox",
        C::Lighting => "lighting",
        C::Generic => "generic",
        C::DataOutlet => "dataoutlet",
        C::VoiceOutlet => "voiceoutlet",
        C::PatchPanel => "patchpanel",
        C::Rack => "rack",
        C::Planting => "planting",
        // What stands on a site is of Revit's Site category, with the project's base points.
        C::Site => "site",
        // Columns' and beams' families share the row of the project's own columns and beams, as Revit's do.
        C::Column => "column",
        C::StructuralColumn => "structuralcolumn",
        C::Beam => "beam",
        C::Mechanical => "mechanical",
        C::Specialty => "specialty",
        C::AudioVisual => "audiovisual",
        C::FireProtection => "fireprotection",
        C::FireAlarm => "firealarm",
        C::Entourage => "entourage",
        C::IrrigationSprinkler => "irrigationsprinkler",
        C::IrrigationValve => "irrigationvalve",
        C::Hanger => "hanger",
        C::Annotation | C::TitleBlock => "annotation",
        // A profile and a truss family are never placed or drawn by themselves; a baluster family, as its railing's part.
        C::Door | C::Window | C::Profile | C::Truss | C::Baluster => return None,
    })
}

/// The category views and Object Styles know element `e` by: its own, but for a component, which is of its family's category
/// (`component` when its family is gone, or is a door's or a window's).
pub fn category_of(m: &Model, e: &Element) -> &'static str {
    match e {
        Element::Component(c) => m.families.get(&c.family).and_then(|f| component_category(f.category)).unwrap_or(COMPONENT),
        // A 3D view's dimensions are Dimensions to its Visibility/Graphics.
        Element::Dimension3D(_) => "dimension",
        // A camera view is drawn as its mark on a plan, one of the Cameras; a 3D view with no camera is drawn nowhere.
        Element::View3D(v) if v.camera.is_some() => "camera",
        other => other.category(),
    }
}

/// The category a person knows element `e` by: a component is of its family's, a title block a title block, the rest their own.
pub fn named_category(m: &Model, e: &Element) -> &'static str {
    match e {
        Element::Component(_) => category_of(m, e),
        _ => m.parameter_category(e),
    }
}

/// Whether views draw element `e`, and so may hide it and override it: whether they draw its category ([`category_of`]).
pub fn draws(m: &Model, e: &Element) -> bool {
    drawn(category_of(m, e))
}

/// Whether `id`, in the graphics of view `view`, names that view's section box: a 3D view's own id, once it has a box (on or
/// off).
pub fn is_section_box(m: &Model, view: Option<Id>, id: Id) -> bool {
    view == Some(id) && matches!(m.elements.get(id), Some(Element::View3D(v)) if v.section_box.is_some())
}

/// The category view `view` knows `id` by: [`category_of`] its element, or [`SECTION_BOX`] for the view's own box. None for
/// what isn't in the project.
pub fn category_in(m: &Model, view: Option<Id>, id: Id) -> Option<&'static str> {
    if is_section_box(m, view, id) { Some(SECTION_BOX) } else { m.elements.get(id).map(|e| category_of(m, e)) }
}

/// Whether view `view` may hide `id` and override it: an element views draw ([`draws`]), or the view's own section box.
pub fn draws_in(m: &Model, view: Option<Id>, id: Id) -> bool {
    category_in(m, view, id).is_some_and(drawn)
}

/// How 3D view `view` draws the frame of its section box: what its graphics say of the box itself, and where they say nothing,
/// of the Section Boxes category. None where either hides it, frame and grips; the box cuts the view all the same.
pub fn section_box_frame(m: &Model, view: Id) -> Option<Override> {
    let Some(g) = graphics_of(m, view) else { return Some(Override::default()) };
    let g = g.resolved(m);
    let whole = g.categories.get(SECTION_BOX).cloned().unwrap_or_default();
    let o = g.elements.get(&m.guid(view)).map_or_else(|| whole.clone(), |own| own.over(&whole));
    (!o.hidden).then_some(o)
}

/// Whether `category` is one of the model's: a row of [`MODEL`], or `component`, which names the family categories.
pub fn is_model(category: &str) -> bool {
    MODEL.contains(&category) || category == COMPONENT
}

/// Whether views draw elements of `category`, or hide and show it (a subcategory).
pub fn drawn(category: &str) -> bool {
    is_model(category)
        || ANNOTATION.contains(&category)
        || SCANS.contains(&category)
        || IMPORTED.contains(&category)
        || sub(category).is_some()
}

/// How much of a mass a 3D view sees through, percent, unless its graphics say otherwise.
pub const MASS_TRANSPARENCY: u8 = 60;

/// The most overrides a view holds (by category, and by element), the filters it applies, and the view
/// filters and view templates a project has.
pub const MAX_ENTRIES: usize = 100_000;
pub const MAX_APPLIED: usize = 32;
pub const MAX_FILTERS: usize = 64;
pub const MAX_TEMPLATES: usize = 64;
/// The most edges of Linework a view holds: each is split out of its element's lines when the view is drawn.
pub const MAX_LINEWORK: usize = 2000;

/// How much a view draws of what it cuts. Coarse: the cut in one poché, an opening only its gap and jambs, a beam in plan one
/// line. Medium: a compound element's layers, each a fill with a line between, and an opening's leaf, swing and glass. Fine:
/// the layers' patterns too, and a floor's surface pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Detail {
    Coarse,
    Medium,
    #[default]
    Fine,
}

impl Detail {
    pub const ALL: [Detail; 3] = [Detail::Coarse, Detail::Medium, Detail::Fine];

    /// What it is called, in English.
    pub fn name(self) -> &'static str {
        match self {
            Detail::Coarse => ui_msg!("Coarse"),
            Detail::Medium => ui_msg!("Medium"),
            Detail::Fine => ui_msg!("Fine"),
        }
    }

    /// A level of detail by its English name, in any case.
    pub fn parse(s: &str) -> Option<Detail> {
        Detail::ALL.into_iter().find(|d| d.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// How a 3D view draws its surfaces. Shaded: lit, in their materials' colours and textures. Hidden line: paper-white, with
/// their edges, what a face hides staying hidden. Wireframe: edges only, every one, seen through the faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualStyle {
    #[default]
    Shaded,
    HiddenLine,
    Wireframe,
}

impl VisualStyle {
    pub const ALL: [VisualStyle; 3] = [VisualStyle::Shaded, VisualStyle::HiddenLine, VisualStyle::Wireframe];

    /// What it is called, in English.
    pub fn name(self) -> &'static str {
        match self {
            VisualStyle::Shaded => ui_msg!("Shaded"),
            VisualStyle::HiddenLine => ui_msg!("Hidden Line"),
            VisualStyle::Wireframe => ui_msg!("Wireframe"),
        }
    }

    /// A style by its name, in any case, its words apart by a space, an underscore or nothing: `Hidden Line`, `hidden_line`.
    pub fn parse(s: &str) -> Option<VisualStyle> {
        let plain = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        VisualStyle::ALL.into_iter().find(|v| plain(v.name()) == plain(s))
    }
}

/// The scales, 1 : n, a view's annotation is sized for and a viewport shows it at.
pub const SCALES: std::ops::RangeInclusive<f64> = 1.0..=100_000.0;

/// How a line is dashed: not at all, or in dashes or dots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dash {
    Solid,
    Dashed,
    Dotted,
}

impl Dash {
    /// The on and off lengths a line is drawn with, px, on paper `k` times [`crate::sheet::DENSITY`] pixels to the mm.
    pub(crate) fn pattern(self, k: f32) -> Option<Vec<f32>> {
        match self {
            Dash::Solid => None,
            Dash::Dashed => crate::render::on_paper(&crate::render::DASHED, k),
            Dash::Dotted => crate::render::on_paper(&[2.0, 4.0], k),
        }
    }
}

/// A colour as JSON gives it: `[r, g, b]`, each 0 to 255, or `"#rrggbb"`.
mod rgb {
    use serde::{Deserialize, Deserializer, Serializer};
    use serde_json::Value;

    pub fn serialize<S: Serializer>(c: &Option<[u8; 3]>, s: S) -> Result<S::Ok, S::Error> {
        match c {
            Some(c) => s.collect_seq(c),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u8; 3]>, D::Error> {
        let v = Value::deserialize(d)?;
        if v.is_null() {
            return Ok(None);
        }
        crate::commands::colour(&v)
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom(format!("{v} isn't a colour: [r, g, b], each 0 to 255, or \"#rrggbb\"")))
    }
}

/// One overridden pattern layer. No pattern explicitly hides the layer; no layer override inherits it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PatternFill {
    pub pattern: Option<String>,
    pub color: [u8; 3],
}

/// How lines and fills draw: line settings, the solid fill colour, and independent pattern layers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    #[serde(with = "rgb", skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<Pen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<Dash>,
    #[serde(with = "rgb", skip_serializing_if = "Option::is_none")]
    pub fill: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<PatternFill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<PatternFill>,
    /// In plans, suppress this style's interior paint; false explicitly restores it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_fill: Option<bool>,
}

impl Style {
    pub fn is_empty(&self) -> bool {
        *self == Style::default()
    }

    /// This style's settings, and `base`'s where it has none.
    fn over(&self, base: &Style) -> Style {
        Style {
            color: self.color.or(base.color),
            weight: self.weight.or(base.weight),
            dash: self.dash.or(base.dash),
            fill: self.fill.or(base.fill),
            foreground: self.foreground.clone().or_else(|| base.foreground.clone()),
            background: self.background.clone().or_else(|| base.background.clone()),
            no_fill: self.no_fill.or(base.no_fill),
        }
    }

    fn check(&self, who: &str) -> Result<(), String> {
        if let Some(w) = self.weight
            && !w.is_valid()
        {
            return Err(format!("{who}: a line weight is a pen, 0 (a hairline) to {MAX_PEN}, not {}", w.0));
        }
        Ok(())
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(x: &u8) -> bool {
    *x == 0
}

fn is_fine(d: &Detail) -> bool {
    *d == Detail::Fine
}

fn is_shaded(v: &VisualStyle) -> bool {
    *v == VisualStyle::Shaded
}

/// How a view draws something: hidden, or its lines and fills as they are in projection and
/// where the view cuts them, lightened (`halftone`, halfway to the paper), and seen through
/// (`transparency`, percent): its surfaces in 3D, its surface patterns' solid fills in a plan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Override {
    #[serde(skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "Style::is_empty")]
    pub projection: Style,
    #[serde(skip_serializing_if = "Style::is_empty")]
    pub cut: Style,
    #[serde(skip_serializing_if = "is_false")]
    pub halftone: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub transparency: u8,
    /// Shown, a subcategory hidden unless a view shows it ([`Sub::off`]).
    #[serde(skip_serializing_if = "is_false")]
    pub shown: bool,
    /// How a point cloud's points are coloured: by their own colours, their height or their intensity (Revit's Color Mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan: Option<ScanColour>,
    /// The ends of a grid's line the view draws its head at; none, both, as its type draws them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heads: Option<GridHeads>,
}

/// The ends of a grid's line a view draws its head at: the start and the end it was drawn from and to in a plan, its foot and
/// its top in a section or an elevation. What a head is stays its type's ([`crate::grids::GridSymbol`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridHeads {
    Start,
    End,
    #[default]
    Both,
    None,
}

impl GridHeads {
    /// The one with a head at the start, at the end, at both or at neither.
    pub fn of([start, end]: [bool; 2]) -> GridHeads {
        match (start, end) {
            (true, true) => GridHeads::Both,
            (true, false) => GridHeads::Start,
            (false, true) => GridHeads::End,
            (false, false) => GridHeads::None,
        }
    }

    /// Whether the start and the end have a head.
    pub fn ends(self) -> [bool; 2] {
        [matches!(self, GridHeads::Start | GridHeads::Both), matches!(self, GridHeads::End | GridHeads::Both)]
    }
}

/// What a view colours a point cloud's points by: their own colours (`normal`), their height (`elevation`, through
/// [`RAMP`] from `low` to `high`, mm in the model, or the scan's own foot and head where they aren't given), or their
/// intensity (`intensity`, grey from the least to the most in the file; a scan with none keeps its own colours).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanColour {
    pub by: ScanBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<f64>,
}

/// What [`ScanColour`] colours by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanBy {
    #[default]
    Normal,
    Elevation,
    /// By intensity, through the colours of [`RAMP`] from the weakest return to the strongest, as a surveyor's viewer shows it.
    Intensity,
}

/// The colours a height runs through, from the foot to the head: blue, cyan, green, yellow, red.
pub const RAMP: [Rgb; 5] = [Rgb(0, 0, 255), Rgb(0, 255, 255), Rgb(0, 255, 0), Rgb(255, 255, 0), Rgb(255, 0, 0)];

/// The colour `t` of the way along [`RAMP`], clamped to its ends.
pub fn ramp(t: f64) -> Rgb {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 } * (RAMP.len() - 1) as f64;
    let i = (t.floor() as usize).min(RAMP.len() - 2);
    let f = t - i as f64;
    let (a, b) = (RAMP[i], RAMP[i + 1]);
    let mix = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * f).round().clamp(0.0, 255.0) as u8;
    Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// The colour of intensity `v` (0 to 255 over its file's range) of a scan whose intensities rank as `levels` says
/// ([`crate::cloud::Cloud::intensity_levels`]): along [`RAMP`] by its rank, so what's weak is blue and what's strong is red.
pub fn intensity_colour(v: u8, levels: &[u8; 256]) -> Rgb {
    ramp(f64::from(levels[usize::from(v)]) / 255.0)
}

impl ScanColour {
    fn check(&self, who: &str) -> Result<(), String> {
        for (k, v) in [("low", self.low), ("high", self.high)] {
            if v.is_some_and(|v| !(v.is_finite() && v.abs() <= crate::model::MAX_COORD)) {
                return Err(format!("{who}: the scan's colours' {k} is a height in mm, not {v:?}"));
            }
        }
        if let (Some(lo), Some(hi)) = (self.low, self.high)
            && lo >= hi
        {
            return Err(format!("{who}: the scan's colours run from a low ({lo}) below their high ({hi})"));
        }
        Ok(())
    }
}

impl Override {
    pub(crate) fn check_patterns(&self, m: &Model) -> Result<(), String> {
        for s in [&self.projection, &self.cut] {
            for name in [&s.foreground, &s.background].into_iter().flatten().filter_map(|p| p.pattern.as_ref()) {
                if !m.fill_patterns.contains_key(name) {
                    return Err(format!("there's no fill pattern `{name}`"));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn patterns_mut(&mut self) -> impl Iterator<Item = &mut String> {
        [&mut self.projection, &mut self.cut]
            .into_iter()
            .flat_map(|s| [&mut s.foreground, &mut s.background])
            .flatten()
            .filter_map(|p| p.pattern.as_mut())
    }

    pub fn is_empty(&self) -> bool {
        *self == Override::default()
    }

    /// This override's settings, and `base`'s where it has none.
    fn over(&self, base: &Override) -> Override {
        Override {
            hidden: self.hidden || base.hidden,
            projection: self.projection.over(&base.projection),
            cut: self.cut.over(&base.cut),
            halftone: self.halftone || base.halftone,
            transparency: if self.transparency > 0 { self.transparency } else { base.transparency },
            shown: self.shown || base.shown,
            scan: self.scan.or(base.scan),
            heads: self.heads.or(base.heads),
        }
    }

    pub(crate) fn check(&self, who: &str) -> Result<(), String> {
        self.projection.check(&format!("{who} projection"))?;
        self.cut.check(&format!("{who} cut"))?;
        if self.transparency > 100 {
            return Err(format!("{who}: transparency is a percent, 0 to 100, not {}", self.transparency));
        }
        if let Some(c) = &self.scan {
            c.check(who)?;
        }
        Ok(())
    }
}

/// A view filter a view applies: its override for what the filter picks out (hidden, or drawn
/// another way). Filters apply in order, the first prevailing where they disagree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "AppliedJson", into = "AppliedJson")]
pub struct Applied {
    pub filter: String,
    pub over: Override,
}

/// An applied filter as JSON has it: the override's settings beside the filter's name.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppliedJson {
    filter: String,
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    projection: Style,
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    cut: Style,
    #[serde(default, skip_serializing_if = "is_false")]
    halftone: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    transparency: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scan: Option<ScanColour>,
}

impl From<AppliedJson> for Applied {
    fn from(a: AppliedJson) -> Applied {
        let over = Override {
            hidden: a.hidden,
            projection: a.projection,
            cut: a.cut,
            halftone: a.halftone,
            transparency: a.transparency,
            shown: false,
            scan: a.scan,
            // No filter picks grids.
            heads: None,
        };
        Applied { filter: a.filter, over }
    }
}

impl From<Applied> for AppliedJson {
    fn from(a: Applied) -> AppliedJson {
        let Override { hidden, projection, cut, halftone, transparency, scan, .. } = a.over;
        AppliedJson { filter: a.filter, hidden, projection, cut, halftone, transparency, scan }
    }
}

/// Which hidden edges a floor plan shows automatically. Independent of the desktop's workspace preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Discipline {
    #[default]
    Architectural,
    Structural,
    Mechanical,
    Electrical,
    Plumbing,
    Coordination,
}

impl Discipline {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A plan can follow its discipline or explicitly show or suppress hidden edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowHiddenLines {
    #[default]
    ByDiscipline,
    All,
    None,
}

impl ShowHiddenLines {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A view's visibility and graphics: overrides by category (`categories`, the category's name),
/// by the project's view filters, and by element (`elements`, its GUID); the template it follows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Graphics {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub categories: BTreeMap<String, Override>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Applied>,
    /// By element, its GUID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub elements: BTreeMap<Guid, Override>,
    /// The phase it shows (the project's last unless it says), and the phase filter that says how
    /// each status of what's in it shows (every status as its category does, unless it says).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase_filter: Option<String>,
    /// The design option it shows of each set, by set (a set's primary, unless it says).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// The scale, 1 : `scale`, a plan's or a section's annotation is sized for; none, annotation keeps its size on screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// How much it draws of what it cuts.
    #[serde(skip_serializing_if = "is_fine")]
    pub detail: Detail,
    /// How a 3D view draws its surfaces.
    #[serde(skip_serializing_if = "is_shaded")]
    pub style: VisualStyle,
    /// Canvas grid owned by this view, or supplied by its view template.
    #[serde(skip_serializing_if = "crate::background_grid::BackgroundGrid::is_default")]
    pub background_grid: crate::background_grid::BackgroundGrid,
    /// Revit's Linework: an edge of an element drawn in a line style of the view's own, or not at all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub linework: Vec<Linework>,
    /// The layers of each CAD drawing it hides, by the drawing's name: Revit's Imported Categories, layer by layer.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<String, BTreeSet<String>>,
    /// The kinds a plan tags as they are drawn in it, each as a tag type's `of` says it, and the type of its tags; none, the kind's
    /// default ([`crate::tag_drawn`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_new: BTreeMap<String, Option<String>>,
    /// How stairs show in this view's plan, in place of what their types say; none, as each type says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stairs: Option<crate::model::PlanShows>,
    /// Which north is up in a plan: project north, or true north (turned by the active location's angle to it).
    #[serde(skip_serializing_if = "Orientation::is_project")]
    pub orientation: Orientation,
    #[serde(skip_serializing_if = "Discipline::is_default")]
    pub discipline: Discipline,
    #[serde(skip_serializing_if = "ShowHiddenLines::is_default")]
    pub show_hidden_lines: ShowHiddenLines,
    /// The ground coloured by its elevation, slope or aspect, or by what grading cuts and fills: the view's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_analysis: Option<crate::site::colours::SurfaceAnalysis>,
    /// Where stormwater runs on the ground, drawn in this view: arrows down the slope, valleys, low points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<crate::site::flow::Shown>,
    /// The month (1 to 12) its plants are drawn in: what blooms in it has its flowers' colour. None, all are in leaf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<u8>,
    /// How a 3D view draws its plants.
    #[serde(default, skip_serializing_if = "Plants::is_simple")]
    pub plants: Plants,
    /// How it draws a pipe, duct, tray or conduit passing under another in plan: broken (none: so), dashed or drawn
    /// through (Revit's Show Hidden Lines for MEP).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mep_hidden: Option<crate::routing::display::Hidden>,
    /// What it colours its irrigation by, in place of the systems' colours: the view's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub irrigation_colors: Option<crate::irrigation::colours::By>,
    /// How its links show: by link type and by link ([`crate::link::shown`]).
    #[serde(default, skip_serializing_if = "crate::link::shown::Links::is_empty")]
    pub links: crate::link::shown::Links,
}

/// How a 3D view draws its plants: not at all, as the plant family's simple shapes, or as low-poly ones
/// ([planting](../../../docs/areas/planting.md#low-poly-plants)), which no view but Hidden Line outlines. The model never
/// changes, only the view; plans, sections, exports to IFC and every measure keep the simple shapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plants {
    None,
    #[default]
    Simple,
    LowPoly,
}

impl Plants {
    pub const ALL: [Plants; 3] = [Plants::None, Plants::Simple, Plants::LowPoly];

    pub fn is_simple(&self) -> bool {
        *self == Plants::Simple
    }

    /// Its name on screen, in English.
    pub fn label(self) -> &'static str {
        match self {
            Plants::None => bimcraft_i18n::ui_msg!("None"),
            Plants::Simple => bimcraft_i18n::ui_msg!("Simple"),
            Plants::LowPoly => bimcraft_i18n::ui_msg!("Low Poly"),
        }
    }

    /// As a command takes it.
    pub fn key(self) -> &'static str {
        match self {
            Plants::None => "none",
            Plants::Simple => "simple",
            Plants::LowPoly => "low_poly",
        }
    }
}

/// Which north a plan has up, as Revit's view Orientation: Project North (the model's y), or True North (the active
/// location's), the plan turned on screen by the angle between them; the model never moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    #[default]
    ProjectNorth,
    TrueNorth,
}

impl Orientation {
    pub fn is_project(&self) -> bool {
        *self == Orientation::ProjectNorth
    }
}

/// An edge of `element` as the view draws it, from `from` to `to` (mm in the view's terms), in line style `style` instead
/// of its own; none, it isn't drawn (Revit's `<Invisible lines>`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Linework {
    pub element: Guid,
    pub from: crate::geom::P2,
    pub to: crate::geom::P2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

impl Graphics {
    pub fn is_default(&self) -> bool {
        *self == Graphics::default()
    }

    /// The scale, 1 : n, these hold a view at in a project in `units`: their own, else the units' default (1 : 100, or
    /// 1/8" = 1'-0"). Every plan, section and elevation has a scale, so what it draws is paper at that scale: its
    /// lettering, marks and pens. Read it of [`Graphics::resolved`] for the one in force, as [`scale_of`] does.
    pub fn scale_n(&self, units: crate::units::Units) -> f64 {
        self.scale.unwrap_or_else(|| units.default_scale())
    }

    /// Apply this to the resolved settings, including any plan template.
    pub fn shows_hidden_lines(&self) -> bool {
        match self.show_hidden_lines {
            ShowHiddenLines::ByDiscipline => !matches!(self.discipline, Discipline::Architectural | Discipline::Coordination),
            ShowHiddenLines::All => true,
            ShowHiddenLines::None => false,
        }
    }

    /// The settings in force: these, but for the groups the template followed controls, which are its.
    pub fn resolved(&self, m: &Model) -> std::borrow::Cow<'_, Graphics> {
        let Some(t) = self.template.as_ref().and_then(|n| m.view_templates.get(n)) else { return std::borrow::Cow::Borrowed(self) };
        let mut g = self.clone();
        if t.controls.contains(&Group::Categories) {
            g.categories = t.graphics.categories.clone();
        }
        if t.controls.contains(&Group::Stairs) {
            g.stairs = t.graphics.stairs;
        }
        if t.controls.contains(&Group::Tags) {
            g.tag_new = t.graphics.tag_new.clone();
        }
        if t.controls.contains(&Group::Filters) {
            g.filters = t.graphics.filters.clone();
        }
        if t.controls.contains(&Group::Phase) {
            (g.phase, g.phase_filter) = (t.graphics.phase.clone(), t.graphics.phase_filter.clone());
        }
        if t.controls.contains(&Group::Options) {
            g.options = t.graphics.options.clone();
        }
        if t.controls.contains(&Group::Links) {
            g.links = t.graphics.links.clone();
        }
        if t.controls.contains(&Group::Scale) {
            g.scale = t.graphics.scale;
        }
        if t.controls.contains(&Group::Discipline) {
            g.discipline = t.graphics.discipline;
        }
        if t.controls.contains(&Group::ShowHiddenLines) {
            g.show_hidden_lines = t.graphics.show_hidden_lines;
        }
        if t.controls.contains(&Group::Detail) {
            g.detail = t.graphics.detail;
        }
        if t.controls.contains(&Group::Style) {
            g.style = t.graphics.style;
        }
        if t.controls.contains(&Group::BackgroundGrid) {
            g.background_grid = t.graphics.background_grid;
        }
        std::borrow::Cow::Owned(g)
    }

    /// The view template it follows, when that controls `group`: the group's settings aren't the view's own to change.
    pub fn controlled_by(&self, m: &Model, group: Group) -> Option<&str> {
        let name = self.template.as_deref()?;
        m.view_templates.get(name)?.controls.contains(&group).then_some(name)
    }

    /// Whether it hides and overrides nothing: its scale and detail level change what the drawing code draws, not what a
    /// view's [`Look`] says to leave out.
    fn draws_as_is(&self) -> bool {
        (&self.template, &self.phase, &self.phase_filter) == (&None, &None, &None)
            && self.categories.is_empty()
            && self.filters.is_empty()
            && self.elements.is_empty()
            && self.options.is_empty()
            && self.irrigation_colors.is_none()
            && self.links.is_empty()
    }

    /// Whether a 3D view with these graphics draws category `c`: as [`Graphics::hides`] says, and one of [`OFF_IN_3D`] only
    /// where the view shows it.
    pub fn shows_in_3d(&self, c: &str) -> bool {
        !self.hides(c) && (!OFF_IN_3D.contains(&c) || self.categories.get(c).is_some_and(|o| o.shown))
    }

    /// Whether category or subcategory `c` is hidden: hidden itself, off and not shown, or its category hidden.
    pub fn hides(&self, c: &str) -> bool {
        let own = match self.categories.get(c) {
            Some(o) => o.hidden || (off_unless_shown(c) && !o.shown),
            None => off_unless_shown(c),
        };
        own || parent_of(c).is_some_and(|p| self.hides(p))
            || framing_line_group(c).is_some_and(|g| self.hides(g))
            || (COMPONENTS.contains(&c) && self.hides(COMPONENT))
    }

    /// These with `component` split into the family categories it names: each takes its own override laid over it, and
    /// `component` is gone. What a view draws is the same, and every category has the row an editor shows it by.
    pub fn split_component(&mut self) {
        let Some(all) = self.categories.remove(COMPONENT) else { return };
        for key in COMPONENTS {
            let merged = self.categories.get(key).map_or_else(|| all.clone(), |own| own.over(&all));
            self.categories.insert(key.to_string(), merged);
        }
    }

    /// The category that hides `c` from this view, the one to show to bring it back: `c` itself, else what it is under
    /// (`component`, for a category of a family component). None when it isn't hidden.
    pub fn hidden_by(&self, c: &'static str) -> Option<&'static str> {
        let own = match self.categories.get(c) {
            Some(o) => o.hidden || (off_unless_shown(c) && !o.shown),
            None => off_unless_shown(c),
        };
        if own {
            return Some(c);
        }
        let parent = parent_of(c).or_else(|| COMPONENTS.contains(&c).then_some(COMPONENT))?;
        self.hidden_by(parent)
    }

    /// Whether it is sound in `m`: known categories, overrides in range, filters and the template
    /// there are.
    pub fn check(&self, m: &Model) -> Result<(), String> {
        self.background_grid.check()?;
        self.links.check(m)?;
        crate::tag_drawn::check(m, &self.tag_new)?;
        if let Some(a) = &self.surface_analysis {
            a.check(m)?;
        }
        if let Some(f) = &self.flow {
            f.check()?;
        }
        if self.season.is_some_and(|m| !(1..=12).contains(&m)) {
            return Err("its season is a month, 1 to 12".into());
        }
        if self.categories.len() > MAX_ENTRIES || self.elements.len() > MAX_ENTRIES {
            return Err(format!("it has more than {MAX_ENTRIES} overrides"));
        }
        if self.filters.len() > MAX_APPLIED {
            return Err(format!("it applies {} filters; a view applies up to {MAX_APPLIED}", self.filters.len()));
        }
        for (c, o) in &self.categories {
            if !drawn(c) && m.subcategory(c).is_none() {
                return Err(format!(
                    "`{c}` isn't a category views draw; there are: {}",
                    MODEL
                        .iter()
                        .chain(&ANNOTATION)
                        .chain(&SCANS)
                        .chain(&IMPORTED)
                        .chain(&[COMPONENT])
                        .copied()
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            o.check(&format!("category `{c}`"))?;
            if o.heads.is_some() && c != "grid" {
                return Err(format!("category `{c}`: `heads` says which ends of a grid's line have a head, so only `grid` takes it"));
            }
        }
        for (id, o) in &self.elements {
            o.check(&format!("element {id}"))?;
            if o.heads.is_some() && m.elements.get(*id).is_some_and(|e| !matches!(e, Element::Grid(_))) {
                return Err(format!("element {}: `heads` says which ends of a grid's line have a head, and it isn't a grid", m.shown(*id)));
            }
        }
        if self.linework.len() > MAX_LINEWORK {
            return Err(format!(
                "it has {} edges of Linework; a view holds up to {MAX_LINEWORK}, so take some off (linework with remove)",
                self.linework.len()
            ));
        }
        for (i, l) in self.linework.iter().enumerate() {
            let ends = [l.from, l.to];
            if !ends.iter().all(|p| p.is_finite() && p.0.abs() <= crate::model::MAX_COORD && p.1.abs() <= crate::model::MAX_COORD) {
                return Err(format!("Linework edge {i}: its ends are numbers within {} mm", crate::model::MAX_COORD));
            }
            if let Some(st) = &l.style
                && !m.line_styles.contains_key(st)
            {
                return Err(format!("Linework edge {i}: there's no line style `{st}`{}", known(m.line_styles.keys())));
            }
        }
        for o in self.categories.values().chain(self.elements.values()).chain(self.filters.iter().map(|a| &a.over)) {
            o.check_patterns(m)?;
        }
        if self.layers.len() > crate::cad::MAX_CADS || self.layers.values().any(|l| l.len() > crate::model::MAX_HIDDEN) {
            return Err(format!(
                "it hides layers of more than {} CAD drawings, or more than {} of one",
                crate::cad::MAX_CADS,
                crate::model::MAX_HIDDEN
            ));
        }
        for (cad, layers) in &self.layers {
            if let Some(n) = std::iter::once(cad).chain(layers).find(|n| n.chars().count() > crate::model::MAX_TEXT) {
                return Err(format!("the layer or drawing `{n}` is longer than {} characters", crate::model::MAX_TEXT));
            }
        }
        let mut seen = BTreeSet::new();
        for a in &self.filters {
            if !m.view_filters.contains_key(&a.filter) {
                return Err(format!("there's no view filter `{}`{}", a.filter, known(m.view_filters.keys())));
            }
            if !seen.insert(a.filter.as_str()) {
                return Err(format!("filter `{}` is applied twice", a.filter));
            }
            a.over.check(&format!("filter `{}`", a.filter))?;
        }
        if let Some(t) = &self.template
            && !m.view_templates.contains_key(t)
        {
            return Err(format!("there's no view template `{t}`{}", known(m.view_templates.keys())));
        }
        if let Some(p) = &self.phase
            && !m.phases.contains(p)
        {
            return Err(format!("there's no phase `{p}` (there are: {})", m.phases.join(", ")));
        }
        if let Some(f) = &self.phase_filter
            && !m.phase_filters.contains_key(f)
        {
            return Err(format!("there's no phase filter `{f}`{}", known(m.phase_filters.keys())));
        }
        if let Some(n) = self.scale
            && !SCALES.contains(&n)
        {
            return Err(format!("its scale 1 : {n} isn't between 1 : {} and 1 : {}", SCALES.start(), SCALES.end()));
        }
        if self.options.len() > crate::phasing::MAX_OPTION_SETS {
            return Err(format!(
                "it chooses options of {} sets; a project has up to {}",
                self.options.len(),
                crate::phasing::MAX_OPTION_SETS
            ));
        }
        for (set, option) in &self.options {
            match m.option_sets.get(set) {
                None => return Err(format!("there's no design option set `{set}`{}", known(m.option_sets.keys()))),
                Some(s) if !s.options.contains(option) => {
                    return Err(format!("design option set `{set}` has no option `{option}` (there are: {})", s.options.join(", ")));
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

/// ` (there are: a, b)`, or nothing when there are none.
fn known<'a>(names: impl Iterator<Item = &'a String>) -> String {
    let names: Vec<&str> = names.map(String::as_str).collect();
    if names.is_empty() { String::new() } else { format!(" (there are: {})", names.join(", ")) }
}

/// A view filter: the elements of its categories that hold every one of its rules (a schedule
/// filter's: a field, how to compare it, a value), for views to hide or override.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewFilter {
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<schedule::Filter>,
}

impl ViewFilter {
    /// The elements it picks out.
    pub fn matching(&self, m: &Model) -> BTreeSet<Id> {
        schedule::picks(m, &self.categories, &self.rules)
    }
}

impl ViewFilter {
    /// Whether it is sound: categories there are schedules of, and rules every one of them has.
    pub fn check(&self, m: &Model) -> Result<(), String> {
        if self.categories.is_empty() {
            return Err(format!("it needs categories, one or more of: {}", schedule::filtered().join(", ")));
        }
        for c in &self.categories {
            if !schedule::filtered().contains(&c.as_str()) {
                return Err(format!("`{c}` isn't a category filters pick from; there are: {}", schedule::filtered().join(", ")));
            }
        }
        schedule::check_rules(m, &self.categories, &self.rules)
    }
}

/// A group of a view's settings a template can control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    /// The categories' overrides and which are hidden.
    Categories,
    /// The filters applied.
    Filters,
    /// A plan's view range.
    Range,
    /// The phase it shows and its phase filter.
    Phase,
    /// The design options it shows.
    Options,
    /// A plan's, section's or elevation's scale.
    Scale,
    /// A plan's, section's or elevation's detail level.
    Detail,
    /// A 3D view's visual style.
    Style,
    /// The canvas background grid display settings.
    #[serde(rename = "background_grid")]
    BackgroundGrid,
    /// How a plan shows stairs, on the level below them, their own and the level above.
    Stairs,
    /// The kinds a plan tags as they are drawn in it.
    Tags,
    Discipline,
    #[serde(rename = "show_hidden_lines")]
    ShowHiddenLines,
    /// How its links show.
    Links,
}

impl Group {
    pub const ALL: [Group; 14] = [
        Group::Categories,
        Group::Filters,
        Group::Range,
        Group::Phase,
        Group::Options,
        Group::Scale,
        Group::Detail,
        Group::Style,
        Group::BackgroundGrid,
        Group::Stairs,
        Group::Tags,
        Group::Discipline,
        Group::ShowHiddenLines,
        Group::Links,
    ];
}

/// The kind of view a template is for, as Revit's are: plans (floor and ceiling), elevations and sections, or 3D views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ViewKind {
    #[serde(rename = "plan")]
    Plan,
    #[serde(rename = "section")]
    Section,
    #[serde(rename = "3d")]
    ThreeD,
}

impl ViewKind {
    pub const ALL: [ViewKind; 3] = [ViewKind::Plan, ViewKind::Section, ViewKind::ThreeD];

    /// The kind view element `e` is, if it is a view a template can be for.
    pub fn of(e: &Element) -> Option<ViewKind> {
        match e {
            Element::Level(_) | Element::PlanView(_) => Some(ViewKind::Plan),
            // A reference section is a mark, no view.
            Element::Section(v) | Element::Elevation(v) => v.target.is_none().then_some(ViewKind::Section),
            Element::View3D(_) => Some(ViewKind::ThreeD),
            _ => None,
        }
    }

    /// The groups a template for this kind of view holds: a plan's view range and stair display, a 3D view's visual style,
    /// the scale, detail level and background grids of the others.
    pub fn groups(self) -> Vec<Group> {
        Group::ALL
            .into_iter()
            .filter(|g| {
                !matches!(
                    (self, g),
                    (ViewKind::Plan, Group::Style)
                        | (
                            ViewKind::Section,
                            Group::Range | Group::Style | Group::Stairs | Group::Tags | Group::Discipline | Group::ShowHiddenLines
                        )
                        | (
                            ViewKind::ThreeD,
                            Group::Range
                                | Group::Scale
                                | Group::Detail
                                | Group::BackgroundGrid
                                | Group::Stairs
                                | Group::Tags
                                | Group::Discipline
                                | Group::ShowHiddenLines
                        )
                )
            })
            .collect()
    }
}

/// A view template: settings under a name for views to follow, the groups in `controls`, for views of `kind` (any, when it
/// says none).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewTemplate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ViewKind>,
    pub controls: BTreeSet<Group>,
    #[serde(default, skip_serializing_if = "Graphics::is_default")]
    pub graphics: Graphics,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_range: Option<ViewRange>,
}

impl ViewTemplate {
    /// Whether it is sound: its graphics are a view's, without the parts that are a view's own.
    pub fn check(&self, m: &Model) -> Result<(), String> {
        if self.graphics.template.is_some() || !self.graphics.elements.is_empty() {
            return Err("a template holds categories and filters; the elements and the template a view follows are its own".into());
        }
        self.graphics.check(m)?;
        if let Some(r) = &self.view_range {
            crate::view_range::range_ok("its", r, true)?;
        }
        Ok(())
    }
}

/// The view templates a new project starts with, named in `language`: three plan templates for the electrical disciplines,
/// each controlling the view's categories alone (its scale, detail and range stay the view's own). Power draws luminaires in
/// halftone behind the outlets and equipment; Lighting hides the outlets; Ceiling keeps luminaires and cable trays and hides
/// what stands on the floor or the wall. A project from before has none, unless it made them.
pub fn starter_templates(language: Language) -> BTreeMap<String, ViewTemplate> {
    let template = |hidden: &[&str], halftone: &[&str]| {
        let mut categories = BTreeMap::new();
        for c in hidden {
            categories.insert((*c).to_string(), Override { hidden: true, ..Override::default() });
        }
        for c in halftone {
            categories.insert((*c).to_string(), Override { halftone: true, ..Override::default() });
        }
        ViewTemplate {
            kind: Some(ViewKind::Plan),
            controls: BTreeSet::from([Group::Categories]),
            graphics: Graphics { categories, ..Graphics::default() },
            view_range: None,
        }
    };
    [
        (msg!("Electrical Power"), template(&[], &["lighting"])),
        (msg!("Electrical Lighting"), template(&["outlet"], &[])),
        (msg!("Electrical Ceiling"), template(&["outlet", "switch", "equipment", "dataoutlet", "voiceoutlet", "patchpanel", "rack"], &[])),
    ]
    .into_iter()
    .map(|(name, t)| (language.word(name).to_string(), t))
    .collect()
}

/// Whether the project's view filters and view templates are sound.
pub(crate) fn check_project(m: &Model) -> Result<(), String> {
    if m.view_filters.len() > MAX_FILTERS {
        return Err(format!("the project has {} view filters; it holds up to {MAX_FILTERS}", m.view_filters.len()));
    }
    if m.view_templates.len() > MAX_TEMPLATES {
        return Err(format!("the project has {} view templates; it holds up to {MAX_TEMPLATES}", m.view_templates.len()));
    }
    let named = |who: &str, n: &str| {
        if n.trim().is_empty() || n.chars().count() > MAX_NAME {
            Err(format!("{who} `{n}`: a name is 1 to {MAX_NAME} characters"))
        } else {
            Ok(())
        }
    };
    for (n, f) in &m.view_filters {
        named(ui_msg!("view filter"), n)?;
        f.check(m).map_err(|e| format!("view filter `{n}`: {e}"))?;
    }
    for (n, t) in &m.view_templates {
        named(ui_msg!("view template"), n)?;
        t.check(m).map_err(|e| format!("view template `{n}`: {e}"))?;
    }
    Ok(())
}

/// Whether changing view `old` into `new` leaves be what the view template `new` follows controls:
/// its categories, its filters, phase, design options, scale, detail level, visual style, a plan's view range and stair display.
/// (Unfollowing and changing in one go is fine.)
pub fn check_followed(m: &Model, old: &Element, new: &Element) -> Result<(), String> {
    let (Some(a), Some(b)) = (graphics_of_element(old), graphics_of_element(new)) else { return Ok(()) };
    let Some((name, t)) = b.template.as_ref().and_then(|n| Some((n, m.view_templates.get(n)?))) else { return Ok(()) };
    let follows = |what: Group, same: bool, label: &str| {
        if t.controls.contains(&what) && !same {
            return Err(format!("its {label} follow view template `{name}`; change the template, or unfollow it (`template: null`)"));
        }
        Ok(())
    };
    follows(Group::Categories, a.categories == b.categories, "categories")?;
    follows(Group::Filters, a.filters == b.filters, "filters")?;
    follows(Group::Phase, (&a.phase, &a.phase_filter) == (&b.phase, &b.phase_filter), "phase and phase filter")?;
    follows(Group::Options, a.options == b.options, "design options")?;
    follows(Group::Links, a.links == b.links, "linked models")?;
    follows(Group::Scale, a.scale == b.scale, "scale")?;
    follows(Group::Discipline, a.discipline == b.discipline, "discipline")?;
    follows(Group::ShowHiddenLines, a.show_hidden_lines == b.show_hidden_lines, "hidden lines")?;
    follows(Group::Detail, a.detail == b.detail, "detail level")?;
    follows(Group::Style, a.style == b.style, "visual style")?;
    follows(Group::BackgroundGrid, a.background_grid == b.background_grid, "background grids")?;
    follows(Group::Stairs, a.stairs == b.stairs, "stair display")?;
    follows(Group::Tags, a.tag_new == b.tag_new, "tagging as you draw")?;
    if let (Element::Level(x), Element::Level(y)) = (old, new) {
        follows(Group::Range, x.view_range == y.view_range, "view range")?;
    }
    if let (Element::PlanView(x), Element::PlanView(y)) = (old, new) {
        follows(Group::Range, x.view_range == y.view_range, "view range")?;
    }
    Ok(())
}

/// The graphics element `e` holds, if it is a view.
pub fn graphics_of_element(e: &Element) -> Option<&Graphics> {
    match e {
        Element::Level(l) => Some(&l.graphics),
        Element::PlanView(v) => Some(&v.graphics),
        Element::Section(v) | Element::Elevation(v) => Some(&v.graphics),
        Element::View3D(v) => Some(&v.graphics),
        Element::DetailView(v) => Some(&v.graphics),
        Element::DraftingView(v) => Some(&v.graphics),
        _ => None,
    }
}

/// The scale, 1 : n, view `id` is held at: its own, or its template's where that controls it, else its project units'
/// default.
pub fn scale_of(m: &Model, id: impl Key) -> f64 {
    // A rebar detail has a scale of its own, and no graphics.
    if let Some(Element::RebarDetail(rd)) = m.elements.get(id) {
        return rd.scale;
    }
    // So has a graphical column schedule.
    if let Some(Element::ColumnSchedule(cs)) = m.elements.get(id) {
        return cs.scale;
    }
    // A detail view stands at the scale it was made at, whatever a template of its parent's says.
    if let Some(Element::DetailView(v)) = m.elements.get(id) {
        return v.scale;
    }
    // A drafting view's scale is its own: it shows no model a template could control.
    if let Some(Element::DraftingView(v)) = m.elements.get(id) {
        return v.scale;
    }
    graphics_of(m, id).map_or_else(|| m.units.default_scale(), |g| g.resolved(m).scale_n(m.units))
}

/// Holds view `view` of `m` at 1 : `n`, whatever its template says of its scale: for a model a front end draws, as a sheet
/// draws a view placed at a scale of its own, never for the project's.
pub fn hold_at_scale(m: &mut Model, view: Id, n: f64) {
    match m.elements.get_mut(view) {
        Some(Element::DetailView(v)) => return v.scale = n,
        Some(Element::DraftingView(v)) => return v.scale = n,
        _ => {}
    }
    let own = graphics_of(m, view).map(|g| Graphics { template: None, scale: Some(n), ..g.resolved(m).into_owned() });
    let source = m.elements.id(m.plan_source(view)).and_then(|id| m.elements.get_mut(id));
    if let (Some(own), Some(g)) = (own, source.and_then(graphics_mut)) {
        *g = own;
    }
}

/// The graphics view `view` holds, to change.
pub fn graphics_mut(e: &mut Element) -> Option<&mut Graphics> {
    match e {
        Element::Level(l) => Some(&mut l.graphics),
        Element::PlanView(v) => Some(&mut v.graphics),
        Element::Section(v) | Element::Elevation(v) => Some(&mut v.graphics),
        Element::View3D(v) => Some(&mut v.graphics),
        Element::DetailView(v) => Some(&mut v.graphics),
        Element::DraftingView(v) => Some(&mut v.graphics),
        _ => None,
    }
}

/// The graphics view `view` holds: a level's, a plan view's, a section's, an elevation's or a 3D view's. A dependent view has
/// its parent's.
pub fn graphics_of(m: &Model, view: impl Key) -> Option<&Graphics> {
    graphics_of_element(m.elements.get(m.plan_source(view))?)
}

/// The phase a view shows: its graphics' phase, or the project's last phase when it names none
/// (as [`Each`] resolves it). Geometry that varies by phase — a floor's composition — is built
/// for this phase, never for another view's.
pub(crate) fn phase_of<'a>(m: &'a Model, own: &'a Graphics) -> Option<&'a str> {
    let g = own.resolved(m);
    // `resolved` may borrow a template's graphics; its phase name still names a project phase.
    match g.phase.as_deref() {
        Some(name) => m.phases.iter().find(|p| p.as_str() == name).map(String::as_str),
        None => m.phases.last().map(String::as_str),
    }
}

/// How a view through graphics `g` draws work of `status`, by its phase filter: none
/// where the filter doesn't display it, the project's override for it where it overrides,
/// and the plain override where it draws by category.
fn status_presentation(m: &Model, g: &Graphics, status: crate::phasing::Status) -> Option<Override> {
    let filter = g.phase_filter.as_deref().and_then(|n| m.phase_filters.get(n));
    match filter.map_or(crate::phasing::Presentation::ByCategory, |f| f.of(status)) {
        crate::phasing::Presentation::NotDisplayed => None,
        crate::phasing::Presentation::Overridden => Some(m.phase_overrides.get(&status).cloned().unwrap_or_default()),
        crate::phasing::Presentation::ByCategory => Some(Override::default()),
    }
}

/// How a view through graphics `g` draws demolished work, by its phase filter.
fn demolished_presentation(m: &Model, g: &Graphics) -> Option<Override> {
    status_presentation(m, g, crate::phasing::Status::Demolished)
}

/// How a view through graphics `g` draws new work, by its phase filter.
fn new_presentation(m: &Model, g: &Graphics) -> Option<Override> {
    status_presentation(m, g, crate::phasing::Status::New)
}

/// Elements absent from a view's phase or phase filter. Geometry uses this set as well as the look:
/// a hidden opening must not keep cutting its host wall.
pub(crate) fn omitted_by_phase(m: &Model, own: &Graphics) -> BTreeSet<Id> {
    let g = own.resolved(m);
    let each = Each::of(m, &g);
    // Even with no phase parameters a part may follow a layer in a composition.
    if each.filter.is_none() && !crate::phasing::any(m) {
        return m
            .composed_elements()
            .into_iter()
            .flat_map(|id| m.parts_of(id))
            .filter(|&id| m.elements.get(id).is_some_and(|e| crate::phasing::status(m, e, each.at).is_none()))
            .collect();
    }
    m.elements
        .iter()
        .filter_map(|(&id, e)| match crate::phasing::status(m, e, each.at) {
            None if e.params().is_some() => Some(id),
            Some(status) if each.filter.is_some_and(|filter| filter.of(status) == crate::phasing::Presentation::NotDisplayed) => Some(id),
            _ => None,
        })
        .collect()
}

/// Shafts that do not cut geometry in this view: before creation, after demolition (unless a
/// legacy floor patch still fills the historic opening), hidden by the phase filter, or in an
/// unselected design option. A shaft remains a cutter in its demolition phase so its opening can
/// be shown with the demolition override there.
pub(crate) fn shafts_not_cutting(m: &Model, own: &Graphics) -> BTreeSet<Id> {
    let shafts = m.rare("shaft");
    if shafts.is_empty() {
        return BTreeSet::new();
    }
    let g = own.resolved(m);
    let each = Each::of(m, &g);
    // Keep the historic cutter for projects made by the first retrofit prototype: those files have
    // a floor patch naming the shaft, and the patch fills the opening while the original stays cut.
    let legacy_fills: BTreeSet<Id> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Floor(f) => Some(f.shaft_exclusions.iter().filter_map(|guid| m.elements.id(*guid))),
            _ => None,
        })
        .flatten()
        .collect();
    shafts
        .into_iter()
        .filter(|&id| {
            let Some(e) = m.elements.get(id) else { return false };
            let created = crate::phasing::value(m, e, crate::phasing::CREATED).and_then(|name| crate::phasing::index(m, name)).unwrap_or(0);
            let demolished = crate::phasing::value(m, e, crate::phasing::DEMOLISHED).and_then(|name| crate::phasing::index(m, name));
            let outside_phases = created > each.at || (demolished.is_some_and(|at| at < each.at) && !legacy_fills.contains(&id));
            let hidden_by_filter = crate::phasing::status(m, e, each.at)
                .is_some_and(|status| each.filter.is_some_and(|filter| filter.of(status) == crate::phasing::Presentation::NotDisplayed));
            outside_phases || hidden_by_filter || !crate::phasing::option_shown(m, &g, e)
        })
        .collect()
}

/// Where the phase a view of graphics `own` shows stands in the project's order.
pub(crate) fn phase_at(m: &Model, own: &Graphics) -> usize {
    Each::of(m, &own.resolved(m)).at
}

/// What a view's phase, phase filter and design options make of the model's geometry, beyond hiding elements: two views of an
/// equal one have the same solids, and can share them. The default is the model whole, as every view of a project with no
/// phases has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Phased {
    /// The elements it leaves out ([`omitted_by_phase`]): they cut none of the others.
    pub(crate) omitted: BTreeSet<Id>,
    /// The shafts that cut nothing in it ([`shafts_not_cutting`]).
    pub(crate) shafts: BTreeSet<Id>,
    /// The phase its elements' compositions are read in (floors', walls', columns' and beams'): the last at or before the view's
    /// in which any of them changes, so that views of phases between two changes share. None where none has one of its own.
    pub(crate) phase: Option<String>,
}

impl Phased {
    /// Of a view of graphics `own`.
    pub(crate) fn of(m: &Model, own: &Graphics) -> Phased {
        Phased { omitted: omitted_by_phase(m, own), shafts: shafts_not_cutting(m, own), phase: composed_phase(m, own) }
    }

    /// Of view `view`.
    pub(crate) fn in_view(m: &Model, view: impl Key) -> Phased {
        graphics_of(m, view).map_or_else(|| Phased::of(m, &Graphics::default()), |own| Phased::of(m, own))
    }

    /// Whether it leaves the model whole.
    #[cfg(test)]
    pub(crate) fn is_whole(&self) -> bool {
        *self == Phased::default()
    }
}

/// [`Phased::phase`] of a view of graphics `own`.
fn composed_phase(m: &Model, own: &Graphics) -> Option<String> {
    let mut changes: BTreeSet<usize> = BTreeSet::new();
    for id in m.composed_elements() {
        for (phase, demolishes) in m.elements.get(id).map(crate::phasing::compositions).unwrap_or_default() {
            let Some(at) = crate::phasing::index(m, phase) else { continue };
            changes.insert(at);
            // A layer demolished in a phase is gone in the next, with no composition of its own written there.
            if demolishes {
                changes.insert(at + 1);
            }
        }
    }
    if changes.is_empty() {
        return None;
    }
    let at = phase_of(m, own).and_then(|n| crate::phasing::index(m, n))?;
    // Before the first change every element is its type's, as in the first phase (none would read the last).
    m.phases.get(changes.range(..=at).next_back().copied().unwrap_or(0)).cloned()
}

/// What a view's graphics come to for each element of the model. Its maps are shared by its copies: a look is kept with the
/// model ([`crate::derived::Derived::look`]) and brought up to date by what an edit changed.
#[derive(Clone, PartialEq)]
pub struct Look {
    hidden: Arc<BTreeSet<Id>>,
    /// Shafts that do not cut in this view: before creation, after demolition, or in another option.
    shaft_cutters: Arc<BTreeSet<Id>>,
    /// The layers of each CAD drawing it hides, by the drawing's name.
    layers: BTreeMap<String, BTreeSet<String>>,
    paint: Arc<BTreeMap<Id, Override>>,
    /// The colour a 3D view shades an element in where nothing in `paint` says one: the irrigation's, by what the view colours it by.
    tint: Arc<BTreeMap<Id, [u8; 3]>>,
    /// How element `id`'s lines in subcategory `key` are drawn where the view says so of that subcategory: its row's override
    /// over its category's, under the filters and the element's own.
    sub_paint: Arc<BTreeMap<(Id, &'static str), Override>>,
    /// The links it draws in halftone, by id, and which link each linked element is of ([`Model::origins`]): kept as a rule, not
    /// for each element, as a link may hold a hundred thousand.
    faded_links: Arc<BTreeSet<Id>>,
    origins: Arc<crate::link::Origins>,
    /// What the links shown as underlays build, which a plan, a section and an elevation draw under the project's.
    underlaid: Arc<BTreeSet<Id>>,
    style: VisualStyle,
    /// The section box a 3D view is cut to, its min and max corners, while it's on.
    section: Option<([f64; 3], [f64; 3])>,
    /// While its section box is dragged, the box the view had before: what casts its shadows until the drag's command
    /// runs, so a shadow map isn't made for every move of the mouse.
    section_before: Option<Option<([f64; 3], [f64; 3])>>,
    /// A 3D view's Graphic Display Options: its edges, silhouettes and ambient shadows.
    display: crate::view3d::DisplayOptions,
    /// A 3D view's light worked out: the sun's also moves with the project's place, which the options don't say.
    lit: crate::view3d::light::Lit,
    /// How it looks at a family's forms and at what detail, which their Visibility Settings read (F8).
    forms: crate::family::visibility::FormView,
    /// The parts of stairs it hides, a bit for each tag ([`StairPart::tag`]); none, those hidden unless a view shows them.
    parts_hidden: Option<u16>,
    /// The subcategories of a family's category it hides (a door's Opening, a family's own): the forms drawn in them are left
    /// out of the solids it draws ([`crate::subcategory::tag`]).
    subs_hidden: Arc<BTreeSet<String>>,
    /// What the view's rows for a curtain wall's panels and its mullions say.
    parts: [Override; 2],
    /// How far its halftone lies toward the paper: the project's.
    fade: Fade,
    /// Walls > Framing hidden: a framed wall's structure layer is drawn in place of its members.
    unframed: bool,
    /// The functions of walls' layers it hides, a bit each by [`WALL_LAYERS`]' order.
    hidden_functions: u8,
    /// Floors > Framing hidden: a framed floor's structure layer is drawn in place of its members.
    unframed_floors: bool,
    /// Roofs > Framing hidden: a framed roof's structure layer is drawn in place of its members.
    unframed_roofs: bool,
    /// The subcategories it hides, those off unless shown among them (Toposolids > Folding Lines): a 3D view's lines in one
    /// aren't drawn, as a plan's aren't.
    hidden_subs: Arc<BTreeSet<&'static str>>,
    /// Roofs > Fascias hidden: no roof's fascias drawn.
    fascias_hidden: bool,
    /// Roofs > Gutters hidden: no roof's gutters drawn.
    gutters_hidden: bool,
    /// The canopies in bloom in the view's season, by element and part ([`crate::site::season`]), and their colour.
    bloom: Arc<BTreeMap<(Id, u8), Rgb>>,
    /// The phase the view shows (none: the project's last), which a floor's composition is read in.
    phase: Option<String>,
    /// How demolished work is drawn in this view, by its phase filter: none where the filter
    /// doesn't display it, the project's demolished override where it overrides, and the plain
    /// override where it draws by category. A floor layer demolished in the view's phase is
    /// drawn with this, as a demolished element is.
    demolished: Option<Override>,
    /// How new work is drawn in this view, by its phase filter, as `demolished` is for
    /// work coming down. A wall layer new in the view's phase is drawn with this, as a
    /// new element is.
    new: Option<Override>,
}

impl Default for Look {
    /// A look that says nothing: demolished work drawn by category, as a view with no phase
    /// filter draws it — never hidden for want of a filter.
    fn default() -> Look {
        Look {
            hidden: Default::default(),
            shaft_cutters: Default::default(),
            layers: Default::default(),
            paint: Default::default(),
            tint: Default::default(),
            sub_paint: Default::default(),
            faded_links: Default::default(),
            origins: Default::default(),
            underlaid: Default::default(),
            style: Default::default(),
            section: None,
            section_before: None,
            display: Default::default(),
            lit: Default::default(),
            forms: Default::default(),
            parts_hidden: None,
            subs_hidden: Default::default(),
            parts: Default::default(),
            fade: Default::default(),
            unframed: false,
            hidden_functions: 0,
            unframed_floors: false,
            unframed_roofs: false,
            hidden_subs: Default::default(),
            fascias_hidden: false,
            gutters_hidden: false,
            bloom: Default::default(),
            phase: None,
            demolished: Some(Override::default()),
            new: Some(Override::default()),
        }
    }
}

/// The bits of the stair parts graphics `g` hides; with none, those off unless shown.
fn parts_mask(g: Option<&Graphics>) -> u16 {
    // A property line's buildable volume has the last bit.
    let volume = g.is_none_or(|g| g.hides(crate::site::limits::BUILDABLE));
    let first = if volume { 1u16 << crate::site::limits::VOLUME_PART } else { 0 };
    STAIR_SUBS.iter().chain(RAILING_SUBS.iter()).enumerate().fold(first, |mask, (i, key)| {
        let hidden = g.map_or_else(|| off_unless_shown(key), |g| g.hides(key));
        if hidden { mask | (1 << (i + 1)) } else { mask }
    })
}

/// The key of the row in Visibility/Graphics and Object Styles a part of a curtain wall is under.
pub(crate) fn part_row(kind: crate::curtain::PartKind) -> &'static str {
    match kind {
        crate::curtain::PartKind::Panel => CURTAIN_PARTS[0],
        crate::curtain::PartKind::Mullion => CURTAIN_PARTS[1],
    }
}

/// How far toward the paper halftone draws, percent, until the project says otherwise ([`Model::halftone`]): halfway.
pub const HALFTONE: u8 = 50;

pub(crate) fn default_halftone() -> u8 {
    HALFTONE
}

pub(crate) fn is_default_halftone(v: &u8) -> bool {
    *v == HALFTONE
}

/// How far toward the paper halftone draws, percent: the project's ([`Model::halftone`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fade(pub u8);

impl Default for Fade {
    fn default() -> Fade {
        Fade(HALFTONE)
    }
}

impl Fade {
    /// Model `m`'s halftone.
    pub fn of(m: &Model) -> Fade {
        Fade(m.halftone.clamp(1, 100))
    }

    /// `c` this far toward the paper.
    pub fn apply(self, c: Rgb) -> Rgb {
        let k = u32::from(self.0.min(100));
        let toward = |v: u8| v + ((u32::from(255 - v) * k) / 100) as u8;
        Rgb(toward(c.0), toward(c.1), toward(c.2))
    }
}

/// What the view says of an element of a link it draws in halftone, where it says nothing else of it.
static FADED: std::sync::LazyLock<Override> = std::sync::LazyLock::new(|| Override { halftone: true, ..Override::default() });

/// What [`Look::with`] reads of the model besides its elements, and what it was given: a look kept with the model is of these.
#[derive(Clone)]
pub(crate) struct LookOf {
    own: Graphics,
    phases: Vec<String>,
    phase_filters: BTreeMap<String, crate::phasing::PhaseFilter>,
    phase_overrides: BTreeMap<crate::phasing::Status, Override>,
    option_sets: BTreeMap<String, crate::phasing::OptionSet>,
    view_filters: BTreeMap<String, ViewFilter>,
    view_templates: BTreeMap<String, ViewTemplate>,
    halftone: u8,
    families: crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    types: crate::shared::Identity<crate::model::Types>,
    codes: crate::shared::Identity<crate::codes::Codes>,
    origins: Arc<crate::link::Origins>,
}

impl LookOf {
    pub(crate) fn of(m: &Model, own: &Graphics) -> LookOf {
        LookOf {
            own: own.clone(),
            phases: m.phases.clone(),
            phase_filters: m.phase_filters.clone(),
            phase_overrides: m.phase_overrides.clone(),
            option_sets: m.option_sets.clone(),
            view_filters: m.view_filters.clone(),
            view_templates: m.view_templates.clone(),
            halftone: m.halftone,
            families: m.families.identity(),
            types: m.types.identity(),
            codes: m.codes.identity(),
            origins: Arc::clone(&m.origins),
        }
    }

    /// Whether a look made of these is `m`'s, through `own`.
    pub(crate) fn is(&self, m: &Model, own: &Graphics) -> bool {
        self.families.is_of(&m.families)
            && self.types.is_of(&m.types)
            && self.codes.is_of(&m.codes)
            && self.own == *own
            && Arc::ptr_eq(&self.origins, &m.origins)
            && self.halftone == m.halftone
            && self.phases == m.phases
            && self.phase_filters == m.phase_filters
            && self.phase_overrides == m.phase_overrides
            && self.option_sets == m.option_sets
            && self.view_filters == m.view_filters
            && self.view_templates == m.view_templates
    }
}

impl Look {
    /// What the view says of element `id`: its own override, or for what a link in halftone builds, that.
    fn over(&self, id: Id) -> Option<&Override> {
        self.paint.get(&id).or_else(|| (self.in_faded_link(id) && !self.hidden.contains(&id)).then_some(&*FADED))
    }

    /// Whether `id` is an element of a link this view draws in halftone.
    fn in_faded_link(&self, id: Id) -> bool {
        !self.faded_links.is_empty() && self.origins.get(&id).is_some_and(|(link, _)| self.faded_links.contains(link))
    }

    /// What the links shown as underlays build.
    pub(crate) fn underlaid(&self) -> &Arc<BTreeSet<Id>> {
        &self.underlaid
    }

    /// Whether a plan draws only the outline of this cut or projected surface.
    pub(crate) fn no_fill(&self, id: Id, cut: bool) -> bool {
        self.paint.get(&id).and_then(|o| if cut { o.cut.no_fill } else { o.projection.no_fill }) == Some(true)
    }

    /// The resolved fill layers for the renderer, after category, filter and element precedence.
    pub(crate) fn pattern_style(&self, id: Id, cut: bool) -> Option<&Style> {
        let o = self.over(id)?;
        let s = if cut { &o.cut } else { &o.projection };
        (s.foreground.is_some() || s.background.is_some()).then_some(s)
    }

    pub(crate) fn pattern_styles(&self) -> BTreeMap<Id, [Style; 2]> {
        self.paint
            .iter()
            .filter(|(id, _)| self.pattern_style(**id, false).is_some() || self.pattern_style(**id, true).is_some())
            .map(|(id, o)| (*id, [o.projection.clone(), o.cut.clone()]))
            .collect()
    }

    /// The elements seen through, each by its percent.
    pub(crate) fn transparencies(&self) -> BTreeMap<Id, u8> {
        self.paint.iter().filter(|(_, o)| o.transparency > 0).map(|(id, o)| (*id, o.transparency)).collect()
    }

    /// What view `view` looks like: nothing hidden or painted when it isn't a view, or has no graphics.
    pub fn of(m: &Model, view: impl Key) -> Look {
        let look = graphics_of(m, view).map_or_else(Look::default, |own| Look::with(m, own));
        let display = match m.elements.get(view) {
            Some(Element::View3D(v)) => v.display,
            _ => Default::default(),
        };
        use crate::family::visibility::Seen;
        let seen = match m.elements.get(m.plan_source(view)) {
            Some(Element::Level(_) | Element::PlanView(_)) => Seen::Plan,
            Some(Element::Section(v) | Element::Elevation(v)) => Seen::Along(v.looking()),
            _ => Seen::ThreeD,
        };
        let forms = crate::family::visibility::FormView { seen, ..look.forms };
        let bloom =
            graphics_of(m, view).and_then(|g| g.season).map(|month| Arc::new(crate::site::season::of(m, month))).unwrap_or_default();
        Look { section: m.section_box(view), display, lit: display.light.lit(m), forms, fade: Fade::of(m), bloom, ..look }
    }

    /// How it looks at a family's forms, and at what detail (F8).
    pub fn forms(&self) -> crate::family::visibility::FormView {
        self.forms
    }

    /// This look seeing forms as `forms` says instead.
    pub fn with_forms(self, forms: crate::family::visibility::FormView) -> Look {
        Look { forms, ..self }
    }

    /// Whether it draws a triangle or a solid whose Visibility Settings are packed as `vis`
    /// ([`crate::family::visibility::packed`]): in projection, or (`cut`) as a section's poché.
    pub fn forms_show(&self, vis: u32, cut: bool) -> bool {
        if crate::family::visibility::layer(vis).is_some_and(|f| self.hides_layer(f)) {
            return false;
        }
        if vis & crate::family::visibility::GUTTER == crate::family::visibility::GUTTER {
            return !self.gutters_hidden;
        }
        if vis & crate::family::visibility::FASCIA == crate::family::visibility::FASCIA {
            return !self.fascias_hidden;
        }
        if let Some(sub) = crate::family::visibility::insulation(vis) {
            return !self.hidden_subs.contains(sub);
        }
        match crate::family::visibility::framing(vis) {
            Some(member) if vis & crate::family::visibility::FLOOR != 0 => member != self.unframed_floors,
            Some(member) if vis & crate::family::visibility::ROOF != 0 => member != self.unframed_roofs,
            Some(member) => member != self.unframed,
            None => vis == 0 || self.forms.shows(vis, cut),
        }
    }

    /// Whether it hides walls' layers of function `f`: Walls > Finish, say, hidden.
    pub fn hides_layer(&self, f: crate::model::Function) -> bool {
        WALL_LAYERS.iter().position(|(g, _)| *g == f).is_some_and(|k| self.hidden_functions & (1 << k) != 0)
    }

    /// Whether it hides any wall layers' function: then a wall is drawn as its other layers.
    pub fn hides_layers(&self) -> bool {
        self.hidden_functions != 0
    }

    /// Whether it draws a framed wall's structure layer in place of its members: Walls > Framing hidden.
    pub fn unframed(&self) -> bool {
        self.unframed
    }

    /// Whether it draws a framed floor's structure layer in place of its members: Floors > Framing hidden.
    pub fn unframed_floors(&self) -> bool {
        self.unframed_floors
    }

    /// Whether it hides roofs' fascias: Roofs > Fascias hidden.
    pub fn fascias_hidden(&self) -> bool {
        self.fascias_hidden
    }

    /// Whether it hides roofs' gutters: Roofs > Gutters hidden.
    pub fn gutters_hidden(&self) -> bool {
        self.gutters_hidden
    }

    /// Whether it draws a framed roof's structure layer in place of its members: Roofs > Framing hidden.
    pub fn unframed_roofs(&self) -> bool {
        self.unframed_roofs
    }

    /// How a 3D view draws its edges and shadows: its Graphic Display Options.
    pub fn display(&self) -> crate::view3d::DisplayOptions {
        self.display
    }

    /// Where its light comes from, worked out.
    pub fn lit(&self) -> crate::view3d::light::Lit {
        self.lit
    }

    /// Whether it casts shadows: asked to, and lit by a light that stands in the model (the viewer's casts none).
    pub fn casts_shadows(&self) -> bool {
        self.display.cast_shadows && matches!(self.lit, crate::view3d::light::Lit::From(_))
    }

    /// Whether what casts a shadow in it is what does in `other`: the same but for its visual style, its display options
    /// and its light, which change how a picture is drawn and not what stands in it, and for a section box being dragged.
    pub fn casts_as(&self, other: &Look) -> bool {
        let (section, section_before) = (other.section, other.section_before);
        self.shadow_section() == other.shadow_section()
            && Look { style: other.style, display: other.display, lit: other.lit, section, section_before, ..self.clone() } == *other
    }

    /// Whether it looks as `other` does but for where the light comes from and whether it casts shadows: what the card
    /// draws with the mesh it holds, handed the other light and its shadow map.
    pub fn same_but_light(&self, other: &Look) -> bool {
        let display =
            crate::view3d::DisplayOptions { light: other.display.light, cast_shadows: other.display.cast_shadows, ..self.display };
        Look { display, lit: other.lit, ..self.clone() } == *other
    }

    /// The section box the view is cut to, its min and max corners: none unless it's a 3D view with one turned on.
    pub fn section_box(&self) -> Option<([f64; 3], [f64; 3])> {
        self.section
    }

    /// This look cut to section box `section` instead: a box being dragged, before its command runs.
    pub fn with_section_box(self, section: Option<([f64; 3], [f64; 3])>) -> Look {
        Look { section, ..self }
    }

    /// This look with its section box at `section` while the box is dragged: drawn cut to it, its shadows still cast by
    /// what the box held when the drag began ([`Look::shadow_section`]).
    pub fn dragging_section_box(self, section: Option<([f64; 3], [f64; 3])>) -> Look {
        Look { section_before: Some(self.shadow_section()), section, ..self }
    }

    /// The section box that says what casts shadows in it: its own, or while that is dragged, the one before the drag.
    pub fn shadow_section(&self) -> Option<([f64; 3], [f64; 3])> {
        self.section_before.unwrap_or(self.section)
    }

    /// This look with elements `ids` hidden too: what a scene before an edit still holds of what the edit made again, or a
    /// family's preview of its scratch project's levels.
    pub fn without(mut self, ids: &BTreeSet<Id>) -> Look {
        Arc::make_mut(&mut self.hidden).extend(ids);
        self
    }

    /// What the default 3D view looks like: as its own view's graphics say once something has changed
    /// them, else as those of a view with none (its last phase, and its sets' primary options).
    pub fn of_3d(m: &Model) -> Look {
        m.default_3d().map_or_else(|| Look::with(m, &Graphics::default()), |id| Look::of(m, id))
    }

    /// What 3D view `view` looks like: as its own graphics say when it is a 3D view (a camera view, or `{3D}` itself), else
    /// as the default 3D view looks ([`Look::of_3d`]).
    pub fn of_3d_view(m: &Model, view: Option<Id>) -> Look {
        match view {
            Some(v) if matches!(m.elements.get(v), Some(Element::View3D(_))) => Look::of(m, v),
            _ => Look::of_3d(m),
        }
    }

    /// What a view with graphics `own` looks like.
    /// ponytail: worked out on every draw; cache it per model and view if a filter on a slow field
    /// (a room's area) makes redraws slow.
    pub fn with(m: &Model, own: &Graphics) -> Look {
        let look = m.derived.look(m, own);
        // Its twin, which tests hold it to: the look made of every element.
        #[cfg(test)]
        assert!(look == Look::made(m, own), "the look kept with the model isn't the one made of every element");
        look
    }

    /// Whether [`Look::with`] of `m` through `own` looks at each element: not when the view has no graphics of its own and
    /// nothing in the project is phased, in an option or a mass.
    pub(crate) fn looks_at_each(m: &Model, own: &Graphics) -> bool {
        !(own.draws_as_is() && !crate::phasing::any(m) && m.rare("mass").is_empty())
    }

    /// What [`Look::with`] starts from: the view's own, before any element.
    fn bare(m: &Model, own: &Graphics, g: &Graphics) -> Look {
        let forms = crate::family::visibility::FormView { detail: g.detail, ..Default::default() };
        let mut look = Look {
            shaft_cutters: Arc::new(shafts_not_cutting(m, g)),
            phase: phase_of(m, g).map(str::to_string),
            demolished: demolished_presentation(m, g),
            new: new_presentation(m, g),
            style: g.style,
            layers: own.layers.clone(),
            forms,
            parts_hidden: Some(parts_mask(Some(g))),
            fade: Fade::of(m),
            unframed: g.hides("framing"),
            hidden_functions: WALL_LAYERS.iter().enumerate().filter(|(_, (_, key))| g.hides(key)).fold(0, |bits, (k, _)| bits | 1 << k),
            unframed_floors: g.hides("floorframing"),
            unframed_roofs: g.hides("roofframing"),
            hidden_subs: Arc::new(SUBCATEGORIES.iter().map(|s| s.key).filter(|k| g.hides(k)).collect()),
            fascias_hidden: g.hides("rooffascia"),
            gutters_hidden: g.hides("roofgutter"),
            ..Look::default()
        };
        look.parts = CURTAIN_PARTS.map(|c| g.categories.get(c).cloned().unwrap_or_default());
        let of_a_family = |k: &str| parent_of(k).is_some_and(crate::subcategory::supports);
        let hidden: BTreeSet<String> = g.categories.keys().filter(|k| of_a_family(k) && g.hides(k)).cloned().collect();
        if !hidden.is_empty() {
            look.subs_hidden = Arc::new(hidden);
        }
        look
    }

    /// [`Look::with`] made of every element.
    pub(crate) fn made(m: &Model, own: &Graphics) -> Look {
        let g = own.resolved(m);
        let mut look = Look::bare(m, own, &g);
        // Nothing to look for: no graphics of its own, and nothing in the project phased or in an option.
        if !Look::looks_at_each(m, own) {
            return look;
        }
        let each = Each::of(m, &g);
        let (mut hidden, mut paint, mut sub_paint) = (BTreeSet::new(), BTreeMap::new(), BTreeMap::new());
        let mut into = Into { hidden: &mut hidden, paint: &mut paint, sub_paint: &mut sub_paint };
        for (&id, e) in &m.elements {
            each.put(m, &g, id, e, &mut into);
        }
        look.linked_by(m, &each.links);
        // The irrigation's colours lie under all of that, where it says none.
        if let Some(by) = own.irrigation_colors {
            let tint = crate::irrigation::colours::colours(m, by).of;
            let under = |o: &mut Override, c: [u8; 3]| {
                o.projection.color.get_or_insert(c);
                o.cut.color.get_or_insert(c);
            };
            for (id, c) in &tint {
                under(paint.entry(*id).or_default(), *c);
            }
            for ((id, _), o) in &mut sub_paint {
                if let Some(c) = tint.get(id) {
                    under(o, *c);
                }
            }
            look.tint = tint.into();
        }
        (look.hidden, look.paint, look.sub_paint) = (hidden.into(), paint.into(), sub_paint.into());
        look
    }

    /// Takes the rules of the view's links: which are drawn lighter, and which lie under the project's elements.
    fn linked_by(&mut self, m: &Model, rules: &BTreeMap<Id, crate::link::shown::Rule>) {
        let of = |says: fn(&crate::link::shown::Rule) -> bool| -> BTreeSet<Id> {
            rules.iter().filter(|(_, r)| says(r)).map(|(id, _)| *id).collect()
        };
        let (faded, under) = (of(|r| r.faded), of(|r| r.underlay));
        self.origins = if faded.is_empty() { Arc::default() } else { Arc::clone(&m.origins) };
        self.faded_links = Arc::new(faded);
        self.underlaid = if under.is_empty() {
            Arc::default()
        } else {
            Arc::new(m.origins.iter().filter(|(_, (link, _))| under.contains(link)).map(|(id, _)| *id).collect())
        };
    }

    /// `self`, a look through `own` of the elements `m`'s were copied from, brought up to `m`'s where `ids` changed; `looked`,
    /// whether it looked at each element. None where it can't be: it looks at each element in one and not the other, or the
    /// view applies filters, which may pick an element by what another says.
    pub(crate) fn updated(&self, m: &Model, own: &Graphics, ids: &BTreeSet<Id>, looked: bool) -> Option<Look> {
        if looked != Look::looks_at_each(m, own) {
            return None;
        }
        if !looked {
            return Some(self.clone());
        }
        let g = own.resolved(m);
        // Nor where it colours the irrigation: one pipe more may be another zone for all after it.
        if !g.filters.is_empty() || own.irrigation_colors.is_some() {
            return None;
        }
        let each = Each::of(m, &g);
        let mut look = self.clone();
        let (hidden, paint, sub_paint) =
            (Arc::make_mut(&mut look.hidden), Arc::make_mut(&mut look.paint), Arc::make_mut(&mut look.sub_paint));
        for &id in ids {
            hidden.remove(&id);
            paint.remove(&id);
        }
        if !sub_paint.is_empty() {
            sub_paint.retain(|(owner, _), _| !ids.contains(owner));
        }
        let mut into = Into { hidden, paint, sub_paint };
        for &id in ids {
            if let Some(e) = m.elements.get(id) {
                each.put(m, &g, id, e, &mut into);
            }
        }
        look.linked_by(m, &each.links);
        look.shaft_cutters = Arc::new(shafts_not_cutting(m, &g));
        look.phase = phase_of(m, &g).map(str::to_string);
        look.demolished = demolished_presentation(m, &g);
        look.new = new_presentation(m, &g);
        Some(look)
    }

    /// Shafts that do not cut in this view, by phase, phase filter and design option.
    pub(crate) fn shafts_not_cutting(&self) -> &BTreeSet<Id> {
        &self.shaft_cutters
    }

    /// The phase the view shows (none: the project's last phase).
    pub(crate) fn phase(&self) -> Option<&str> {
        self.phase.as_deref()
    }

    /// How demolished work is drawn here (none: the phase filter doesn't display it).
    pub(crate) fn demolished(&self) -> Option<&Override> {
        self.demolished.as_ref()
    }

    /// How new work is drawn here (none: the phase filter doesn't display it).
    pub(crate) fn new_work(&self) -> Option<&Override> {
        self.new.as_ref()
    }

    /// How the view draws surfaces in 3D.
    pub fn style(&self) -> VisualStyle {
        self.style
    }

    /// The same look in hidden line, as a section's or an elevation's picture always is, whatever its view says.
    pub fn in_hidden_line(&self) -> Look {
        Look { style: VisualStyle::HiddenLine, ..self.clone() }
    }

    /// The layers of the CAD drawing `cad` the view hides.
    pub fn hidden_layers(&self, cad: &str) -> Option<&BTreeSet<String>> {
        self.layers.get(cad)
    }

    /// Whether element `id` is drawn in halftone.
    pub fn halftone(&self, id: Id) -> bool {
        self.over(id).is_some_and(|o| o.halftone)
    }

    /// Whether the view draws element `id`.
    pub fn shows(&self, id: Id) -> bool {
        !self.hidden.contains(&id)
    }

    /// Whether the view draws part `part` of element `id` (a stair's, by its tag; a family's form drawn in a subcategory, by
    /// that subcategory's tag, [`crate::subcategory::tag`]; 0, the whole of it).
    pub fn shows_part(&self, id: Id, part: u8) -> bool {
        if part >= crate::site::season::CANOPY {
            return self.shows(id);
        }
        if part >= crate::subcategory::FIRST_TAG {
            return self.shows(id) && (self.subs_hidden.is_empty() || crate::subcategory::of_tag(part).is_none_or(|k| self.shows_sub(k)));
        }
        self.shows(id) && (part == 0 || self.parts_hidden.unwrap_or_else(|| parts_mask(None)) & (1u16 << part.min(15)) == 0)
    }

    /// Whether the view draws what a family draws in subcategory `key` of its category: a form's solid, a symbol.
    pub fn shows_sub(&self, key: &str) -> bool {
        !self.subs_hidden.contains(key)
    }

    /// The colour of the edges of element `id`'s solids tagged `part` where the view's row of the subcategory that tag is
    /// ([`crate::subcategory::tag`]) gives its projection lines one; none where it gives none.
    pub(crate) fn sub_edge(&self, id: Id, part: u8) -> Option<Rgb> {
        if part < crate::subcategory::FIRST_TAG || self.sub_paint.is_empty() {
            return None;
        }
        let o = self.sub_paint.get(&(id, crate::subcategory::of_tag(part)?))?;
        let [r, g, b] = o.projection.color?;
        Some(if o.halftone { self.fade.apply(Rgb(r, g, b)) } else { Rgb(r, g, b) })
    }

    /// The colour of element `id`'s fill where the view cuts it, which is `default` unless it says
    /// otherwise: what the drawing code fills the union of cut walls with.
    pub fn cut_fill(&self, id: Id, default: Rgb) -> Rgb {
        let Some(o) = self.over(id) else { return default };
        let base = if self.pattern_style(id, true).is_some() { crate::render::PAPER } else { default };
        let c = o.cut.fill.map_or(base, |[r, g, b]| Rgb(r, g, b));
        if o.halftone { self.fade.apply(c) } else { c }
    }

    /// The colour of the flowers of the canopy that is part `part` of element `id`, in bloom in the view's season.
    pub(crate) fn bloom_of(&self, id: Id, part: u8) -> Option<Rgb> {
        if part < crate::site::season::CANOPY { None } else { self.bloom.get(&(id, part)).copied() }
    }

    /// The colour a 3D view shades element `id` in, `base` unless it says otherwise.
    pub fn surface(&self, id: Id, base: Rgb) -> Rgb {
        let Some(o) = self.over(id) else { return base };
        let c = o.projection.fill.or_else(|| self.tint.get(&id).copied()).map_or(base, |[r, g, b]| Rgb(r, g, b));
        if o.halftone { self.fade.apply(c) } else { c }
    }

    /// What the view colours point cloud `id`'s points by ([`ScanColour`]): their own colours unless it says otherwise.
    pub fn scan_colour(&self, id: Id) -> ScanColour {
        self.paint.get(&id).and_then(|o| o.scan).unwrap_or_default()
    }

    /// Whether the view fills element `id`'s surfaces with a colour of its own (its projection's fill), whatever theirs are.
    pub fn filled(&self, id: Id) -> bool {
        self.over(id).is_some_and(|o| o.projection.fill.is_some())
    }

    /// The colour of the edges of element `id`'s surfaces in a 3D view, and of what a section sees
    /// beyond its line: `base` unless a projection's line colour says otherwise, lighter in halftone.
    pub fn edge(&self, id: Id, base: Rgb) -> Rgb {
        let Some(o) = self.over(id) else { return base };
        let c = o.projection.color.map_or(base, |[r, g, b]| Rgb(r, g, b));
        if o.halftone { self.fade.apply(c) } else { c }
    }

    /// The colour element `id`'s line in subcategory `sub` is drawn in, in a 3D view or past a section's line (a family's
    /// model line): its subcategory's row's projection colour where the view gives one, else as [`Look::edge`] says, `base`
    /// unless something does; none where that row hides it.
    pub fn line_edge(&self, id: Id, sub: Option<&'static str>, base: Rgb) -> Option<Rgb> {
        if sub.is_some_and(|k| self.hidden_subs.contains(k)) {
            return None;
        }
        let Some(o) = sub.and_then(|k| self.sub_paint.get(&(id, k))) else { return Some(self.edge(id, base)) };
        if o.hidden {
            return None;
        }
        let c = o.projection.color.map_or(base, |[r, g, b]| Rgb(r, g, b));
        Some(if o.halftone { self.fade.apply(c) } else { c })
    }

    /// The weight and the pattern the view gives element `id`'s projection lines, where it gives them.
    pub fn projection_line(&self, id: Id) -> (Option<crate::pen::Pen>, Option<Dash>) {
        self.over(id).map_or((None, None), |o| (o.projection.weight, o.projection.dash))
    }

    /// How much of element `id`'s surface a 3D view sees through, percent.
    pub fn transparency(&self, id: Id) -> u8 {
        self.over(id).map_or(0, |o| o.transparency)
    }

    /// Whether grid `id` has a head at the start of its line and at its end, where its type draws one.
    pub fn grid_heads(&self, id: Id) -> [bool; 2] {
        self.over(id).and_then(|o| o.heads).unwrap_or_default().ends()
    }

    /// How far its halftone lies toward the paper.
    pub fn fade(&self) -> Fade {
        self.fade
    }

    /// Whether it changes anything.
    pub fn is_plain(&self) -> bool {
        self.hidden.is_empty()
            && self.paint.is_empty()
            && self.bloom.is_empty()
            && self.faded_links.is_empty()
            && self.parts_hidden.unwrap_or_else(|| parts_mask(None)) == 0
            && self.subs_hidden.is_empty()
            && self.parts.iter().all(Override::is_empty)
            && self.demolished.as_ref().is_some_and(Override::is_empty)
            && self.new.as_ref().is_some_and(Override::is_empty)
    }

    /// What the view's row says of a part of a curtain wall.
    pub(crate) fn part(&self, kind: crate::curtain::PartKind) -> &Override {
        &self.parts[kind as usize]
    }

    /// Whether the view draws this part of a curtain wall, its wall being drawn.
    pub fn shows_curtain_part(&self, kind: crate::curtain::PartKind) -> bool {
        !self.part(kind).hidden
    }

    /// `base`, or the colour `pick` finds in what the view says of a part (`kind`) or else of its element, lighter if either is
    /// in halftone. A part's row goes over its wall's.
    fn coloured(&self, kind: Option<crate::curtain::PartKind>, id: Id, base: Rgb, pick: impl Fn(&Override) -> Option<[u8; 3]>) -> Rgb {
        let (part, own) = (kind.map(|k| self.part(k)), self.over(id));
        let c = part.and_then(&pick).or_else(|| own.and_then(&pick)).map_or(base, |[r, g, b]| Rgb(r, g, b));
        if part.is_some_and(|o| o.halftone) || own.is_some_and(|o| o.halftone) { self.fade.apply(c) } else { c }
    }

    /// [`Look::surface`], for what may be a part of a curtain wall.
    pub(crate) fn surface_of(&self, kind: Option<crate::curtain::PartKind>, id: Id, base: Rgb) -> Rgb {
        let base = self.tint.get(&id).map_or(base, |[r, g, b]| Rgb(*r, *g, *b));
        self.coloured(kind, id, base, |o| o.projection.fill)
    }

    /// [`Look::edge`], for what may be a part of a curtain wall.
    pub(crate) fn edge_of(&self, kind: Option<crate::curtain::PartKind>, id: Id, base: Rgb) -> Rgb {
        self.coloured(kind, id, base, |o| o.projection.color)
    }

    /// [`Look::transparency`], for what may be a part of a curtain wall: its row's, else its element's.
    pub(crate) fn transparency_of(&self, kind: Option<crate::curtain::PartKind>, id: Id) -> u8 {
        kind.map(|k| self.part(k).transparency).filter(|t| *t > 0).unwrap_or_else(|| self.transparency(id))
    }

    /// `d` with its primitives drawn as the view says: the colours, weights and dashes of each
    /// element's lines in projection and cut, its fills, lighter in halftone.
    pub fn dress(&self, d: &mut Drawing) {
        if self.paint.is_empty() && self.sub_paint.is_empty() && self.faded_links.is_empty() {
            return;
        }
        let paper = d.paper();
        let subs = &d.subs;
        for (i, (((prim, owner), part), pen)) in d.prims.iter_mut().zip(&d.owners).zip(&d.parts).zip(d.pens.iter_mut()).enumerate() {
            let sub = subs.get(i).copied().flatten();
            let of_sub = owner.zip(sub).and_then(|k| self.sub_paint.get(&k));
            let Some(over) = of_sub.or_else(|| owner.and_then(|id| self.over(id))) else { continue };
            let style = if *part == Part::Cut { &over.cut } else { &over.projection };
            for prim in prim.paint_mut() {
                match prim {
                    Prim::Line { color, dash, .. } => {
                        if *part != Part::Pattern
                            && let Some([r, g, b]) = style.color
                        {
                            *color = Rgb(r, g, b);
                        }
                        if !matches!(part, Part::Text | Part::Pattern) {
                            if let Some(p) = style.weight {
                                *pen = Some(p);
                            }
                            if let Some(k) = style.dash {
                                *dash = k.pattern(paper);
                            }
                        }
                        if over.halftone {
                            *color = self.fade.apply(*color);
                        }
                    }
                    Prim::Fill { color, .. } => {
                        if *part == Part::LinePattern {
                            if let Some([r, g, b]) = style.color {
                                *color = Rgb(r, g, b);
                            }
                            if pen.is_some()
                                && let Some(p) = style.weight
                            {
                                *pen = Some(p);
                            }
                        } else if !part.is_pattern()
                            && let Some([r, g, b]) = style.fill
                        {
                            *color = Rgb(r, g, b);
                        }
                        if over.halftone {
                            *color = self.fade.apply(*color);
                        }
                    }
                    Prim::Image { .. } | Prim::Text { .. } => {}
                }
            }
        }
    }
}

/// What a look writes of each element into.
struct Into<'a> {
    hidden: &'a mut BTreeSet<Id>,
    paint: &'a mut BTreeMap<Id, Override>,
    sub_paint: &'a mut BTreeMap<(Id, &'static str), Override>,
}

/// What `heads` of grid `id`'s own override in `view` shows its head at `ends` and no more: none where the view's grids have
/// theirs so already, so it goes on following them.
pub fn grid_heads_patch(m: &Model, view: impl Key, id: Id, ends: [bool; 2]) -> Option<GridHeads> {
    let mut without = graphics_of(m, view).cloned().unwrap_or_default();
    if let Some(own) = m.elements.guid(id).and_then(|k| without.elements.get_mut(&k)) {
        own.heads = None;
    }
    (Look::with(m, &without).grid_heads(id) != ends).then_some(GridHeads::of(ends))
}

/// What a look of a model through resolved graphics `g` asks of every element alike: the phase it shows, its phase filter,
/// each applied filter with the elements it picks out, and how each link it says anything of shows.
struct Each<'a> {
    at: usize,
    filter: Option<&'a crate::phasing::PhaseFilter>,
    applied: Vec<(&'a Applied, BTreeSet<Id>)>,
    links: BTreeMap<Id, crate::link::shown::Rule>,
}

impl<'a> Each<'a> {
    fn of(m: &'a Model, g: &'a Graphics) -> Each<'a> {
        // The phase it shows, as where it stands in the project's order, and how its phase filter shows each status.
        let at = g.phase.as_deref().and_then(|n| crate::phasing::index(m, n)).unwrap_or(m.phases.len().saturating_sub(1));
        let filter = g.phase_filter.as_deref().and_then(|n| m.phase_filters.get(n));
        // Each applied filter, and the elements it picks out.
        let applied: Vec<(&Applied, BTreeSet<Id>)> =
            g.filters.iter().filter_map(|a| Some((a, m.view_filters.get(&a.filter)?.matching(m)))).collect();
        Each { at, filter, applied, links: crate::link::shown::rules(m, g) }
    }

    /// What graphics `g` say of element `id`, `e`, written into `look`.
    fn put(&self, m: &Model, g: &Graphics, id: Id, e: &Element, look: &mut Into) {
        let cat = category_of(m, e);
        if !drawn(cat) {
            return;
        }
        // What a link builds goes by the link's own settings where the view has any for it.
        let linked = crate::link::is_linked(id);
        let rule = if linked { m.origins.get(&id).and_then(|(link, _)| self.links.get(link)) } else { None };
        if rule.is_some_and(|r| r.hidden) {
            look.hidden.insert(id);
            return;
        }
        let faded = rule.is_some_and(|r| r.faded);
        let g = rule.and_then(|r| r.graphics.as_ref()).unwrap_or(g);
        // What isn't in its phase isn't there; what its phase filter doesn't display is hidden; what it
        // overrides is drawn as the project's override says, under whatever else the view says.
        let mut base = Override::default();
        if let Some(status) = crate::phasing::status(m, e, self.at) {
            match self.filter.map_or(crate::phasing::Presentation::ByCategory, |f| f.of(status)) {
                crate::phasing::Presentation::NotDisplayed => {
                    look.hidden.insert(id);
                    return;
                }
                crate::phasing::Presentation::Overridden => base = m.phase_overrides.get(&status).cloned().unwrap_or_default(),
                crate::phasing::Presentation::ByCategory => {}
            }
        } else if e.params().is_some() {
            look.hidden.insert(id);
            return;
        }
        // A mass is seen through in 3D unless the view says otherwise.
        if matches!(e, Element::Mass(_)) && base.transparency == 0 {
            base.transparency = MASS_TRANSPARENCY;
        }
        // In a design option the view doesn't show, it isn't shown either.
        if !crate::phasing::option_shown(m, g, e) {
            look.hidden.insert(id);
            return;
        }
        // The category's, then each filter's from the last to the first, then the element's own.
        // A component takes what `component` says of all of them, under what its own category does.
        let all = if COMPONENTS.contains(&cat) {
            g.categories.get(COMPONENT).map_or_else(|| base.clone(), |c| c.over(&base))
        } else {
            base.clone()
        };
        // An element's own override is of the project's: a linked one may bear the GUID of one of them.
        let own = if linked { None } else { m.elements.guid(id).and_then(|k| g.elements.get(&k)) };
        // Each filter's from the last to the first, then the element's own, over `under`.
        let layered = |under: Override| {
            let mut over = under;
            let applied = self.applied.iter().rev().filter(|(_, picked)| !g.filters.is_empty() && picked.contains(&id));
            for (a, _) in applied {
                over = a.over.over(&over);
            }
            if let Some(own) = own {
                over = own.over(&over);
            }
            // The link's halftone is of all of it, whatever its categories say.
            over.halftone |= faded;
            over
        };
        let category = g.categories.get(cat).map_or(all.clone(), |c| c.over(&all));
        // A subcategory's row, over its category's: what its lines are drawn with where it says something.
        // A family's is held by a key that lives as long as a built-in one's, as a drawing tags its lines with it: made
        // only for one this view has a row of.
        let built_in = subcategories(cat).map(|s| (s.key, g.categories.get(s.key)));
        let theirs =
            m.subcategories_of(cat).filter_map(|(k, _)| g.categories.get(&k).map(|row| (crate::subcategory::intern(&k), Some(row))));
        for (key, row) in built_in.chain(theirs) {
            // A framing line by kind goes over its Framing Lines' row, as that goes over the category's.
            let group = framing_line_group(key).and_then(|k| g.categories.get(k));
            if row.is_none() && group.is_none() {
                continue;
            }
            let under = group.map_or_else(|| category.clone(), |r| r.over(&category));
            let o = layered(row.map_or_else(|| under.clone(), |r| r.over(&under)));
            if !o.is_empty() {
                look.sub_paint.insert((id, key), o);
            }
        }
        let over = layered(category);
        // A subcategory's elements go with their category, hidden.
        if over.hidden || sub(cat).is_some_and(|s| g.hides(s.parent)) {
            look.hidden.insert(id);
        } else if faded && over == *FADED {
            // What the look says of it by its link: kept as a rule, not for each.
        } else if !over.is_empty() {
            look.paint.insert(id, over);
        }
    }
}

/// Longest name of a filter or a template.
pub const MAX_NAME: usize = MAX_TEXT;

/// What the graphics tests and the phasing tests share: commands, a house to draw, and ways to read what was drawn.
#[cfg(test)]
pub(crate) mod testing {
    use serde_json::{Value, json};

    use crate::engine::Session;
    use crate::geom::P2;
    use crate::render::{self, Drawing, Prim, Rgb};

    pub(crate) fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    /// An 8 x 6 m box of walls on Level 1 (ids 3 to 6, the bottom one first).
    pub(crate) fn house(s: &mut Session) -> Vec<u64> {
        let r = run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
    }

    pub(crate) fn plan(s: &Session, level: u64) -> Drawing {
        render::plan(&s.model, level, 1600, 1000)
    }

    /// The primitives `id` owns.
    pub(crate) fn owned(d: &Drawing, id: u64) -> Vec<&Prim> {
        d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).flat_map(|(p, _)| p.paint()).collect()
    }

    /// Pen, colour and dash of the lines `id` owns: `u8::MAX` for a line no pen draws (lettering's).
    /// Each line element `id` draws: its pen, its colour and its dashes, px of a sheet's drawing (on the paper, whatever the zoom).
    pub(crate) fn lines(d: &Drawing, id: u64) -> Vec<(u8, Rgb, Option<Vec<f32>>)> {
        let paper = |x: &f32| (x / d.paper() * 100.0).round() / 100.0;
        (d.paint_prims().map(|(i, p)| ((p, &d.owners[i]), &d.pens[i])))
            .filter_map(|((p, o), pen)| match p {
                Prim::Line { color, dash, .. } if *o == Some(id) => {
                    Some((pen.map_or(u8::MAX, |p| p.0), *color, dash.as_ref().map(|v| v.iter().map(paper).collect())))
                }
                _ => None,
            })
            .collect()
    }

    /// How many primitives of `d` have a point within `r` px of model point `at`: what is drawn there.
    pub(crate) fn drawn_near(d: &Drawing, at: P2, r: f32) -> usize {
        let (x, y) = d.view.px(at);
        let near = |p: &(f32, f32)| (p.0 - x).hypot(p.1 - y) <= r;
        d.paint_prims()
            .map(|(_, p)| p)
            .filter(|p| match p {
                Prim::Fill { rings, .. } => rings.iter().flatten().any(near),
                Prim::Line { pts, .. } => pts.iter().any(near),
                Prim::Image { .. } | Prim::Text { .. } => false,
            })
            .count()
    }

    pub(crate) fn pixel(d: &Drawing, p: P2) -> Rgb {
        let pm = tiny_skia::Pixmap::decode_png(&render::png(d).unwrap()).unwrap();
        let (x, y) = d.view.px(p);
        let c = pm.pixel(x as u32, y as u32).unwrap();
        Rgb(c.red(), c.green(), c.blue())
    }

    pub(crate) const RED: Rgb = Rgb(200, 0, 0);
    pub(crate) const PAPER: Rgb = render::PAPER;

    pub(crate) fn picture(s: &mut Session, view: &str, name: &str) -> tiny_skia::Pixmap {
        let path = std::env::temp_dir().join(format!("bimcraft-gfx-{}-{name}.png", std::process::id()));
        run(s, "render", json!({"view": view, "width": 240, "height": 180, "path": path.to_str().unwrap()}));
        let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        pm
    }

    pub(crate) fn painted(pm: &tiny_skia::Pixmap, keep: impl Fn(u8, u8, u8) -> bool) -> usize {
        pm.pixels().iter().filter(|c| keep(c.red(), c.green(), c.blue())).count()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::engine::Session;
    use crate::geom::P2;
    use crate::graphics::Look;
    use crate::graphics::testing::*;
    use crate::model::Element;
    use crate::render::{self, Drawing, POCHE, Prim, Rgb};

    #[test]
    fn a_category_hidden_in_a_view_is_left_out_of_that_view_only() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let room = run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"}))["id"].as_u64().unwrap();
        let grid = run(&mut s, "grid", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        assert!(!owned(&plan(&s, 100000), room).is_empty() && !owned(&plan(&s, 100000), grid).is_empty());
        let r = run(&mut s, "graphics", json!({"view": "Level 1", "hide": ["rooms", "Grids"]}));
        assert_eq!(r["hidden"], json!(["grid", "room"]));
        let d = plan(&s, 100000);
        assert!(owned(&d, room).is_empty(), "the room's tag is gone");
        assert!(owned(&d, grid).is_empty(), "so is the grid");
        assert!(!owned(&d, walls[0]).is_empty(), "the walls stay");
        // Level 2's plan is its own view: its grids are still there.
        assert!(!owned(&plan(&s, 100001), grid).is_empty());
        let r = run(&mut s, "graphics", json!({"view": 100000, "show": ["room"]}));
        assert_eq!(r["hidden"], json!(["grid"]));
        assert!(!owned(&plan(&s, 100000), room).is_empty());
        // Walls hidden leave no poché behind: the fill under their joins goes with them.
        let view = plan(&s, 100000).view;
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["walls"]}));
        assert_eq!(pixel(&render::draw(&s.model, 100000, view), P2(4000.0, 0.0)), PAPER);
    }

    #[test]
    fn an_element_hidden_in_a_view_leaves_the_rest_as_it_was() {
        let mut s = Session::new();
        let walls = house(&mut s);
        assert_eq!(pixel(&plan(&s, 100000), P2(4000.0, 0.0)), POCHE);
        let r = run(&mut s, "graphics", json!({"view": "Level 1", "hide_elements": [walls[0]]}));
        assert_eq!(r["hidden_elements"], json!([walls[0]]));
        let d = plan(&s, 100000);
        assert!(owned(&d, walls[0]).is_empty());
        assert_eq!(pixel(&d, P2(4000.0, 0.0)), PAPER, "no poché where it was");
        assert_eq!(pixel(&d, P2(8000.0, 3000.0)), POCHE, "the east wall is still cut");
        // Its other views still draw it; hidden or not, it's still in the model and still joins.
        assert!(!owned(&plan(&s, 100001), walls[0]).is_empty() || run(&mut s, "elements", json!({"category": "walls"}))["count"] == 4);
        run(&mut s, "graphics", json!({"view": "Level 1", "show_elements": [walls[0]]}));
        assert_eq!(pixel(&plan(&s, 100000), P2(4000.0, 0.0)), POCHE);
    }

    #[test]
    fn cut_and_projection_lines_take_their_own_overrides_in_a_view_alone() {
        let mut s = Session::new();
        let walls = house(&mut s);
        // Low enough to lie under the cut plane: seen from it, in projection.
        let low = run(&mut s, "wall", json!({"points": [[1000, 1000], [3000, 1000]], "height": 1000}))["ids"][0].as_u64().unwrap();
        let up =
            run(&mut s, "wall", json!({"points": [[0, 0], [2000, 0]], "level": "Level 2", "height": 2500}))["ids"][0].as_u64().unwrap();
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[0]).contains(&(10, Rgb(25, 25, 25), None)));
        assert!(lines(&d, low).contains(&(4, Rgb(25, 25, 25), None)));
        run(
            &mut s,
            "graphics",
            json!({"view": "Level 1", "categories": {"walls": {
                "cut": {"color": [200, 0, 0], "weight": 6},
                "projection": {"color": "#0000c8", "weight": 3, "dash": "dashed"}}}}),
        );
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[0]).contains(&(6, RED, None)), "{:?}", lines(&d, walls[0]));
        assert!(lines(&d, low).contains(&(3, Rgb(0, 0, 200), Some(vec![10.0, 5.0]))), "{:?}", lines(&d, low));
        // Another view keeps its own look.
        assert!(lines(&plan(&s, 100001), up).contains(&(10, Rgb(25, 25, 25), None)));
        // An override merges into the last, and null takes a field back.
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": {"cut": {"weight": 2}}}}));
        assert!(lines(&plan(&s, 100000), walls[0]).contains(&(2, RED, None)), "the colour is kept");
        let r = run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": {"cut": {"color": null}}}}));
        assert_eq!(r["categories"]["wall"]["cut"], json!({"weight": 2}));
        assert!(lines(&plan(&s, 100000), walls[0]).contains(&(2, Rgb(25, 25, 25), None)));
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": null}}));
        assert!(lines(&plan(&s, 100000), walls[0]).contains(&(10, Rgb(25, 25, 25), None)));
    }

    #[test]
    fn an_element_override_beats_its_categorys_and_fills_take_their_own_colour() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": {"cut": {"fill": [220, 160, 40]}}}}));
        let d = plan(&s, 100000);
        assert_eq!(pixel(&d, P2(4000.0, 0.0)), Rgb(220, 160, 40));
        assert_eq!(pixel(&d, P2(8000.0, 3000.0)), Rgb(220, 160, 40));
        run(
            &mut s,
            "graphics",
            json!({"view": 100000, "elements": {walls[0].to_string(): {"cut": {"fill": [10, 120, 200], "color": [0, 200, 0]}}}}),
        );
        let d = plan(&s, 100000);
        assert_eq!(pixel(&d, P2(4000.0, 0.0)), Rgb(10, 120, 200), "the wall's own");
        assert_eq!(pixel(&d, P2(8000.0, 3000.0)), Rgb(220, 160, 40), "the others' category's");
        assert!(lines(&d, walls[0]).iter().any(|l| l.1 == Rgb(0, 200, 0)));
        assert!(lines(&d, walls[1]).iter().all(|l| l.1 != Rgb(0, 200, 0)));
        // The walls joined are filled together in each colour, so no seam of the usual grey shows.
        let union = |color: Rgb| {
            d.prims.iter().zip(&d.owners).filter(|(p, o)| o.is_none() && matches!(p, Prim::Fill { color: c, .. } if *c == color)).count()
        };
        assert_eq!((union(POCHE), union(Rgb(10, 120, 200)), union(Rgb(220, 160, 40))), (0, 1, 1));
    }

    #[test]
    fn halftone_draws_a_category_halfway_to_the_paper() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": {"halftone": true}}}));
        let d = plan(&s, 100000);
        let half = |c: u8| c + (255 - c) / 2;
        assert_eq!(pixel(&d, P2(4000.0, 0.0)), Rgb(half(POCHE.0), half(POCHE.1), half(POCHE.2)));
        assert!(lines(&d, walls[0]).contains(&(10, Rgb(half(25), half(25), half(25)), None)));
    }

    #[test]
    fn the_3d_view_hides_and_paints_by_category() {
        let mut s = Session::new();
        house(&mut s);
        let shown = |pm: &tiny_skia::Pixmap| painted(pm, |r, g, b| (r, g, b) != (255, 255, 255));
        assert!(shown(&picture(&mut s, "{3D}", "a")) > 500);
        let r = run(&mut s, "graphics", json!({"view": "{3D}", "categories": {"walls": {"projection": {"fill": [255, 0, 0]}}}}));
        assert_eq!(r["name"], "{3D}");
        let red = |pm: &tiny_skia::Pixmap| painted(pm, |r, g, b| r > 120 && g < 40 && b < 40);
        assert!(red(&picture(&mut s, "{3D}", "b")) > 500, "walls in red");
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["walls"]}));
        assert!(shown(&picture(&mut s, "{3D}", "c")) > 0, "the levels' planes");
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["walls", "levels"]}));
        assert_eq!(shown(&picture(&mut s, "{3D}", "d")), 0, "nothing else to see");
        // The placed 3D view is that same view; the plan is its own.
        assert!(!owned(&plan(&s, 100000), 100002).is_empty());
    }

    #[test]
    fn hiding_a_category_leaves_every_one_of_its_elements_out_of_plans_ceiling_plans_and_sections() {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        s.script(
            r#"column {"at": [5000, 1000]}
               stair {"start": [1000, 1000], "end": [3500, 1000], "railings": true}
               ramp {"start": [1000, 2500], "angle": 0, "height": 500}
               shaft {"boundary": [[7000, 5000], [7800, 5000], [7800, 5800], [7000, 5800]]}
               detail_line {"points": [[1000, 4800], [3000, 4800]]}
               filled_region {"type": "Diagonal Up", "sketch": [[[500, 4900], [2500, 4900]], [[2500, 4900], [2500, 5600]], [[2500, 5600], [500, 5600]], [[500, 5600], [500, 4900]]]}"#,
        )
        .unwrap();
        let ids = |s: &mut Session, category: &str| -> Vec<u64> {
            run(s, "elements", json!({"category": category}))["elements"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["id"].as_u64().unwrap())
                // A sheet's title block is on its sheet, in none of the model's views.
                .filter(|id| s.model.elements.get(*id).is_none_or(|e| s.model.parameter_category(e) != "titleblock"))
                .collect()
        };
        let section = ids(&mut s, "sections")[0];
        let elevation = ids(&mut s, "elevations")[0];
        // Every drawing of the model there is, but the 3D view's.
        let drawings = |s: &Session| -> Vec<Drawing> {
            let view = render::section_fit(&s.model, section, 800, 600);
            let wide = render::section_fit(&s.model, elevation, 800, 600);
            vec![
                plan(s, 100000),
                plan(s, 100001),
                render::ceiling_plan(&s.model, 100000, 1600, 1000),
                render::section(&s.model, section, view),
                render::section(&s.model, elevation, wide),
            ]
        };
        let drawn = |s: &Session, ids: &[u64]| {
            let all = drawings(s);
            ids.iter().filter(|id| all.iter().any(|d| !owned(d, **id).is_empty())).count()
        };
        for category in crate::graphics::MODEL.iter().chain(&crate::graphics::ANNOTATION) {
            let of = ids(&mut s, category);
            if of.is_empty() {
                continue;
            }
            let before = drawn(&s, &of);
            run(&mut s, "graphics", json!({"view": 100000, "hide": [category]}));
            run(&mut s, "graphics", json!({"view": 100001, "hide": [category]}));
            run(&mut s, "graphics", json!({"view": section, "hide": [category]}));
            run(&mut s, "graphics", json!({"view": elevation, "hide": [category]}));
            // The level's ceiling plan is its plan's view.
            assert_eq!(drawn(&s, &of), 0, "{category}: {before} drawn before, and some still are");
            run(&mut s, "graphics", json!({"view": 100000, "reset": true}));
            run(&mut s, "graphics", json!({"view": 100001, "reset": true}));
            run(&mut s, "graphics", json!({"view": section, "reset": true}));
            run(&mut s, "graphics", json!({"view": elevation, "reset": true}));
            // Nothing in the setup is left undrawn, or the test would prove nothing.
            assert!(drawn(&s, &of) > 0, "{category} isn't drawn in any of them");
        }
    }

    /// Cameras are an annotation category, as Revit's: hidden in one plan, they are gone from it, picks and snaps included,
    /// and every other plan of the level still draws them.
    #[test]
    fn hiding_cameras_leaves_them_out_of_that_plan_alone() {
        let mut s = Session::new();
        house(&mut s);
        let camera = |s: &mut Session, eye: [f64; 2]| {
            run(s, "camera", json!({"eye": [eye[0], eye[1], 1600.0], "target": [4000.0, 3000.0, 1200.0]}))["id"].as_u64().unwrap()
        };
        let one = camera(&mut s, [12000.0, 3000.0]);
        let two = camera(&mut s, [-4000.0, 3000.0]);
        let copy = run(&mut s, "duplicate_view", json!({"view": 100000}))["id"].as_u64().unwrap();
        assert!(crate::graphics::ANNOTATION.contains(&"camera"));
        let d = plan(&s, 100000);
        assert!(!owned(&d, one).is_empty() && !owned(&d, two).is_empty(), "both are drawn before");
        let eye = d.view.px(P2(12000.0, 3000.0));
        assert_eq!(render::camera_at(&s.model, 100000, &d.view, eye).map(|(id, _)| id), Some(one), "and snapped to");
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["cameras"]}));
        let d = plan(&s, 100000);
        assert!(owned(&d, one).is_empty() && owned(&d, two).is_empty(), "Cameras hidden: neither is drawn");
        assert_eq!(d.pick(eye, 8.0), None, "nor picked");
        assert_eq!(render::camera_at(&s.model, 100000, &d.view, eye), None, "nor snapped to");
        let other = plan(&s, copy);
        assert!(!owned(&other, one).is_empty() && !owned(&other, two).is_empty(), "another plan of the level still draws them");
    }

    #[test]
    fn hiding_one_camera_hides_that_one_alone() {
        let mut s = Session::new();
        house(&mut s);
        let one =
            run(&mut s, "camera", json!({"eye": [12000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]}))["id"].as_u64().unwrap();
        let two =
            run(&mut s, "camera", json!({"eye": [-4000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": "Level 1", "hide_elements": [one]}));
        let d = plan(&s, 100000);
        assert!(owned(&d, one).is_empty(), "the one hidden is gone");
        assert!(!owned(&d, two).is_empty(), "the other stays");
        assert_eq!(render::camera_at(&s.model, 100000, &d.view, d.view.px(P2(12000.0, 3000.0))), None);
        // And it can be overridden as an element, as a section can.
        run(&mut s, "graphics", json!({"view": "Level 1", "show_elements": [one], "elements": {one.to_string(): {"halftone": true}}}));
        assert!(!owned(&plan(&s, 100000), one).is_empty(), "shown again");
    }

    #[test]
    fn the_graphics_command_takes_cameras_and_a_camera() {
        let mut s = Session::new();
        house(&mut s);
        let one =
            run(&mut s, "camera", json!({"eye": [12000.0, 3000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]}))["id"].as_u64().unwrap();
        for name in ["camera", "cameras", "Cameras"] {
            s.execute("graphics", &json!({"view": "Level 1", "hide": [name]})).unwrap_or_else(|e| panic!("{name}: {e}"));
            s.execute("graphics", &json!({"view": "Level 1", "show": [name]})).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        s.execute("graphics", &json!({"view": "Level 1", "hide_elements": [one]})).unwrap();
        s.execute("graphics", &json!({"view": "Level 1", "categories": {"camera": {"halftone": true}}})).unwrap();
        // A 3D view with no camera of its own is no mark on any plan: still nothing views draw.
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["walls"]}));
        let default = s.model.default_3d().unwrap();
        assert!(s.execute("graphics", &json!({"view": "Level 1", "hide_elements": [default]})).is_err());
    }

    #[test]
    fn hiding_doors_and_windows_leaves_their_openings_in_the_wall() {
        let mut s = Session::new();
        house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        let window = run(&mut s, "window", json!({"at": [8000, 3000]}))["id"].as_u64().unwrap();
        let view = plan(&s, 100000).view;
        let clear = |s: &Session| {
            let d = render::draw(&s.model, 100000, view);
            // Between a window's glass lines, which run along its wall's centre line and its faces.
            (pixel(&d, P2(2000.0, 0.0)) == PAPER, pixel(&d, P2(7950.0, 3000.0)) == PAPER, owned(&d, door).len(), owned(&d, window).len())
        };
        let (c0, c1, doors, windows) = clear(&s);
        assert!(c0 && c1 && doors > 0 && windows > 0, "open to begin with");
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["doors", "windows"]}));
        assert_eq!(clear(&s), (true, true, 0, 0), "the openings stay, the doors and windows are gone");
        run(&mut s, "graphics", json!({"view": 100000, "show": ["doors", "windows"], "hide_elements": [door]}));
        let (c0, c1, doors, windows) = clear(&s);
        assert!(c0 && c1 && doors == 0 && windows > 0);
        // What is left of a hidden door isn't its own: nothing of it can be picked or painted.
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"doors": {"cut": {"fill": [200, 0, 0]}}}}));
        assert_eq!(pixel(&render::draw(&s.model, 100000, view), P2(2000.0, 0.0)), PAPER);
    }

    #[test]
    fn a_doors_swing_is_projection_and_the_rest_of_it_is_cut() {
        let mut s = Session::new();
        house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        run(
            &mut s,
            "graphics",
            json!({"view": 100000, "categories": {"doors": {"projection": {"color": [0, 0, 200]}, "cut": {"color": [200, 0, 0]}}}}),
        );
        let l = lines(&plan(&s, 100000), door);
        let blue = Rgb(0, 0, 200);
        assert!(l.iter().any(|x| x.1 == blue && x.0 == 4), "its swing: {l:?}");
        assert!(l.iter().any(|x| x.1 == RED && x.0 == 7), "its jambs: {l:?}");
        assert!(l.iter().all(|x| x.1 == blue || x.1 == RED));
    }

    #[test]
    fn a_template_called_by_name_alone_is_read_never_made() {
        let mut s = Session::new();
        house(&mut s);
        let before = s.model.clone();
        let e = s.execute("template", &json!({"name": "Nope"})).unwrap_err();
        assert!(e.contains("Nope"), "{e}");
        assert_eq!(*s.model, *before);
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["rooms"]}));
        run(&mut s, "template", json!({"name": "T", "from": 100000}));
        let steps = s.history().len();
        let r = run(&mut s, "template", json!({"name": "T"}));
        assert_eq!(r["hidden"], json!(["room"]));
        assert_eq!(s.history().len(), steps, "reading is no step");
    }

    #[test]
    fn a_view_stops_following_a_template_and_changes_what_it_controlled_in_one_call() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "template", json!({"name": "T", "from": 100000, "controls": ["categories"]}));
        run(&mut s, "graphics", json!({"view": 100001, "template": "T"}));
        let e = s.execute("graphics", &json!({"view": 100001, "hide": ["rooms"]})).unwrap_err();
        assert!(e.contains("`T`"), "{e}");
        let r = run(&mut s, "graphics", json!({"view": 100001, "template": null, "hide": ["rooms"]}));
        assert_eq!((r["template"].clone(), r["hidden"].clone()), (Value::Null, json!(["room"])));
        // Following one that controls them while changing them is the same mistake, made in one go.
        let e = s.execute("graphics", &json!({"view": 100001, "template": "T", "hide": ["grids"]})).unwrap_err();
        assert!(e.contains("`T`"), "{e}");
    }

    #[test]
    fn a_call_that_changes_nothing_makes_nothing_and_leaves_no_undo_step() {
        let mut s = Session::new();
        house(&mut s);
        let (before, steps) = (s.model.clone(), s.history().len());
        for p in [
            json!({"view": "{3D}", "reset": false}),
            json!({"view": "{3D}", "show": ["walls"]}),
            json!({"view": "{3D}", "hide_elements": []}),
            json!({"view": 100000, "show": ["walls"]}),
            json!({"view": 100000, "reset": true}),
            json!({"view": 100000, "categories": {}}),
            json!({"view": 100000}),
        ] {
            run(&mut s, "graphics", p);
        }
        assert!(s.model.default_3d().is_none(), "no {{3D}} view made for nothing");
        assert_eq!((*s.model == *before, s.history().len()), (true, steps));
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["walls"]}));
        assert!(s.model.default_3d().is_some());
        assert_eq!(s.history().len(), steps + 1);
    }

    #[test]
    fn modify_leaves_a_view_what_its_template_controls() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "filter", json!({"name": "F", "categories": ["walls"]}));
        run(&mut s, "template", json!({"name": "T", "from": 100000}));
        run(&mut s, "graphics", json!({"view": 100001, "template": "T"}));
        let before = s.model.clone();
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("modify", &json!({"id": 100001, "graphics": p})).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"categories": {"room": {"hidden": true}}}), "`T`");
        bad(json!({"filters": [{"filter": "F"}]}), "`T`");
        let e = s.execute("modify", &json!({"id": 100001, "view_range": {"cut": 1500}})).unwrap_err();
        assert!(e.contains("`T`") && e.contains("view range"), "{e}");
        assert_eq!(*s.model, *before);
        // Its name, and what the template leaves be: free.
        run(&mut s, "modify", json!({"id": 100001, "name": "Second"}));
        run(&mut s, "modify", json!({"id": 100001, "graphics": {"elements": {"100002": {"hidden": true}}}}));
        run(&mut s, "template", json!({"name": "T", "controls": ["filters"]}));
        run(&mut s, "modify", json!({"id": 100001, "view_range": {"cut": 1500}}));
        run(&mut s, "modify", json!({"id": 100001, "graphics": {"categories": {"room": {"hidden": true}}}}));
        // Unfollowing and changing it together is allowed, as with `graphics`.
        run(&mut s, "template", json!({"name": "T", "controls": ["categories", "range"]}));
        run(&mut s, "modify", json!({"id": 100001, "graphics": {"template": null}, "view_range": {"cut": 1700}}));
        assert_eq!(s.model.plan_range(100001).cut, 3000.0 + 1700.0);
    }

    #[test]
    fn a_cut_weight_leaves_the_thin_lines_between_a_walls_layers_thin() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"ids": [walls[0], walls[1]], "type": "Exterior - 300mm"}));
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": {"cut": {"weight": 8, "dash": "dashed"}}}}));
        run(&mut s, "graphics", json!({"view": section, "categories": {"walls": {"cut": {"weight": 8}}}}));
        let thin = (4, Rgb(25, 25, 25), None);
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[0]).contains(&(8, Rgb(25, 25, 25), Some(vec![10.0, 5.0]))), "the outline");
        assert!(lines(&d, walls[0]).contains(&thin), "the layers' lines");
        let view = render::section_fit(&s.model, section, 800, 600);
        let d = render::section(&s.model, section, view);
        assert!(lines(&d, walls[1]).iter().any(|l| l.0 == 8));
        assert!(lines(&d, walls[1]).contains(&thin), "the layers' lines, in a section");
    }

    #[test]
    fn deleting_an_element_takes_its_overrides_from_every_view() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": 100000, "hide_elements": [walls[0]]}));
        run(
            &mut s,
            "graphics",
            json!({"view": section, "elements": {walls[0].to_string(): {"halftone": true}, walls[1].to_string(): {"halftone": true}}}),
        );
        run(&mut s, "graphics", json!({"view": "{3D}", "hide_elements": [walls[0], walls[2]]}));
        run(&mut s, "delete", json!({"ids": [walls[0]]}));
        let held = |s: &Session, view: u64| match crate::graphics::graphics_of(&s.model, view) {
            Some(g) => g.elements.keys().map(|k| s.model.elements.id(k).unwrap()).collect::<Vec<_>>(),
            _ => panic!("no view {view}"),
        };
        let three_d = s.model.default_3d().unwrap();
        assert_eq!((held(&s, 100000), held(&s, section), held(&s, three_d)), (vec![], vec![walls[1]], vec![walls[2]]));
        run(&mut s, "undo", json!({}));
        assert_eq!(held(&s, 100000), [walls[0]], "undone with it");
    }

    #[test]
    fn a_pick_snaps_to_what_the_view_draws_and_nothing_else() {
        use crate::snap::{Kind, Reach, Snaps, snap};
        let mut s = Session::new();
        let walls = house(&mut s);
        let grid = run(&mut s, "grid", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        let reach = Reach { point: 40.0, line: 20.0 };
        let kind = |s: &Session, at: P2| snap(&s.model, 100000, at, reach, &[], false, &Snaps::default()).kind;
        let (grid_end, corner) = (P2(-995.0, 3005.0), P2(5.0, 5.0));
        assert_eq!((kind(&s, grid_end), kind(&s, corner)), (Kind::Endpoint, Kind::Endpoint));
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["grids"]}));
        assert_ne!(kind(&s, grid_end), Kind::Endpoint, "the grid isn't there to snap to");
        assert_eq!(kind(&s, corner), Kind::Endpoint);
        run(&mut s, "graphics", json!({"view": 100000, "show": ["grids"], "hide_elements": [walls[0], walls[3]]}));
        assert_eq!(kind(&s, grid_end), Kind::Endpoint);
        assert_ne!(kind(&s, corner), Kind::Endpoint, "nor are the walls that met there");
        // Another view's snaps are its own.
        run(&mut s, "graphics", json!({"view": 100001, "hide": ["grids"]}));
        assert_eq!(kind(&s, grid_end), Kind::Endpoint);
        let _ = grid;
    }

    #[test]
    fn tag_all_leaves_out_what_the_plan_hides() {
        let mut s = Session::new();
        house(&mut s);
        let door = run(&mut s, "door", json!({"at": [2000, 0]}))["id"].as_u64().unwrap();
        let window = run(&mut s, "window", json!({"at": [8000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["windows"]}));
        let tagged = |s: &mut Session| -> Vec<u64> {
            let r = run(s, "tag", json!({}));
            let ids: Vec<u64> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
            ids.iter()
                .filter_map(|t| match s.model.elements.get(t) {
                    Some(Element::Tag(x)) => s.model.elements.id(x.host),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(tagged(&mut s), [door], "the window is hidden here");
        run(&mut s, "undo", json!({}));
        run(&mut s, "graphics", json!({"view": 100000, "show": ["windows"], "hide_elements": [door]}));
        assert_eq!(tagged(&mut s), [window]);
        run(&mut s, "undo", json!({}));
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["doors", "windows"]}));
        let e = s.execute("tag", &json!({})).unwrap_err();
        assert!(e.contains("nothing to tag"), "{e}");
        // Asked for by name, a hidden one is tagged all the same: it is a deliberate request.
        run(&mut s, "tag", json!({"ids": [door]}));
    }

    #[test]
    fn views_are_framed_to_what_they_show() {
        use crate::view3d::{self, Scene};
        let mut s = Session::new();
        house(&mut s);
        // A column well above the walls: what a section, a 3D view and a sheet's 3D view frame.
        run(&mut s, "column", json!({"at": [4000, 3000], "height": 9000}));
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        let framed = |s: &Session| {
            let scene = Scene::new(&s.model);
            let look = Look::of_3d(&s.model);
            (
                render::section_fit(&s.model, section, 800, 600),
                scene.fit_in(-45.0, 30.0, 400, 300, &look),
                view3d::camera_in(&s.model, -45.0, 30.0, 0.05, 20.0, &look),
            )
        };
        let all = framed(&s);
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["columns"]}));
        run(&mut s, "graphics", json!({"view": section, "hide": ["columns"]}));
        let some = framed(&s);
        assert_ne!(all.0, some.0, "a section's frame");
        assert_ne!(all.1, some.1, "a 3D view's fit");
        assert_ne!((all.2.width, all.2.height), (some.2.width, some.2.height), "a sheet's 3D view");
        run(&mut s, "graphics", json!({"view": "{3D}", "show": ["columns"]}));
        run(&mut s, "graphics", json!({"view": section, "show": ["columns"]}));
        assert_eq!(framed(&s).0, all.0);
    }

    #[test]
    fn a_wall_under_the_cut_plane_is_hidden_with_the_others() {
        let mut s = Session::new();
        house(&mut s);
        let low = run(&mut s, "wall", json!({"points": [[1000, 1000], [3000, 1000]], "height": 1000}))["ids"][0].as_u64().unwrap();
        assert!(!owned(&plan(&s, 100000), low).is_empty());
        run(&mut s, "graphics", json!({"view": 100000, "hide_elements": [low]}));
        assert!(owned(&plan(&s, 100000), low).is_empty());
        run(&mut s, "graphics", json!({"view": 100000, "show_elements": [low], "hide": ["walls"]}));
        assert!(owned(&plan(&s, 100000), low).is_empty());
    }

    #[test]
    fn a_3d_view_on_a_sheet_is_drawn_as_its_view_says() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "sheet", json!({"name": "Views"}));
        run(&mut s, "place", json!({"sheet": "A101", "view": "{3D}", "scale": 200}));
        // The sheet, the 3D view and its viewport.
        let (sheet, vp) = (100006, 100008);
        let shaded = |s: &Session| {
            let d = crate::sheet::draw(&s.model, sheet).unwrap();
            let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
            let (frame, (ox, oy)) = crate::sheet::frame(&s.model, vp).unwrap();
            (0..frame.width)
                .flat_map(|x| (0..frame.height).map(move |y| (x, y)))
                .filter_map(|(x, y)| pm.pixel(ox as u32 + x, oy as u32 + y))
                .filter(|c| (c.red(), c.green(), c.blue()) != (255, 255, 255))
                .count()
        };
        assert!(shaded(&s) > 100);
        // Levels still show in a 3D view; hide them too so nothing is drawn, while the fit falls back to the whole model.
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["walls", "levels"]}));
        assert_eq!(shaded(&s), 0);
    }

    #[test]
    fn a_3d_view_sees_through_what_it_makes_transparent_and_can_still_pick_it() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "floor", json!({}));
        let scene = crate::view3d::Scene::new(&s.model);
        let cam = scene.fit(-45.0, 50.0, 320, 240);
        let render = |s: &mut Session, walls_as: Value| {
            run(s, "graphics", json!({"view": "{3D}", "reset": true, "categories": {"walls": walls_as}}));
            let look = Look::of_3d(&s.model);
            scene.render_in(&cam, &[], &look)
        };
        let solid = render(&mut s, json!({"halftone": false}));
        let gone = render(&mut s, json!({"hidden": true}));
        let clear = render(&mut s, json!({"transparency": 100}));
        let half = render(&mut s, json!({"transparency": 50}));
        assert_eq!(clear.rgba, gone.rgba, "all the way through, it is as if it were hidden");
        assert_ne!(solid.rgba, gone.rgba);
        // Halfway, a pixel the wall covers is between the wall's and what lies behind it.
        let luma = |img: &crate::view3d::Image, i: usize| {
            img.rgba.get(i * 4..i * 4 + 3).map_or(0, |c| c.iter().map(|v| u32::from(*v)).sum::<u32>())
        };
        let covered: Vec<usize> = (0..320 * 240).filter(|i| luma(&solid, *i) != luma(&gone, *i)).collect();
        assert!(covered.len() > 300);
        let between = covered.iter().filter(|i| {
            let (a, b, m) = (luma(&solid, **i), luma(&gone, **i), luma(&half, **i));
            m >= a.min(b) && m <= a.max(b)
        });
        assert!(between.count() * 10 > covered.len() * 9, "most of them");
        assert!(covered.iter().any(|i| luma(&half, *i) != luma(&solid, *i) && luma(&half, *i) != luma(&gone, *i)));
        // The wall is still what a click on it picks, seen through or not; hidden, it is not.
        let at = covered.iter().copied().find(|i| solid.pick((i % 320) as f64, (i / 320) as f64) == Some(walls[0])).unwrap();
        let (x, y) = ((at % 320) as f64, (at / 320) as f64);
        assert_eq!(half.pick(x, y), Some(walls[0]));
        assert_eq!(clear.pick(x, y), Some(walls[0]));
        assert_ne!(gone.pick(x, y), Some(walls[0]));
        // A section's hidden line does not see through anything.
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": section, "categories": {"walls": {"transparency": 100}}}));
        let view = render::section_fit(&s.model, section, 800, 600);
        let d = render::section(&s.model, section, view);
        assert!(!owned(&d, walls[1]).is_empty());
    }

    #[test]
    fn a_projections_line_colour_draws_the_edges_in_3d_and_beyond_a_sections_line() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        let exactly = |pm: &tiny_skia::Pixmap, c: Rgb| painted(pm, |r, g, b| (r, g, b) == (c.0, c.1, c.2));
        let beyond = |s: &Session, c: Rgb| {
            let view = render::section_fit(&s.model, section, 800, 600);
            let pm = tiny_skia::Pixmap::decode_png(&render::section_png(&s.model, section, view).unwrap()).unwrap();
            exactly(&pm, c)
        };
        let edge = Rgb(48, 48, 48);
        let (edges3d, edges_section) = (exactly(&picture(&mut s, "{3D}", "e0"), edge), beyond(&s, edge));
        assert!(edges3d > 100 && edges_section > 20, "{edges3d} {edges_section}");
        run(&mut s, "graphics", json!({"view": "{3D}", "categories": {"walls": {"projection": {"color": [200, 0, 0]}}}}));
        run(&mut s, "graphics", json!({"view": section, "categories": {"walls": {"projection": {"color": [200, 0, 0]}}}}));
        assert!(exactly(&picture(&mut s, "{3D}", "e1"), RED) > 100, "3D edges in red");
        assert!(beyond(&s, RED) > 20, "a section's lines beyond its line");
        assert_eq!(exactly(&picture(&mut s, "{3D}", "e2"), edge), 0);
        // Halftone lightens them, and an element's own colour beats its category's.
        run(&mut s, "graphics", json!({"view": section, "categories": {"walls": {"projection": {"color": null}, "halftone": true}}}));
        let light = Rgb(48 + (255 - 48) / 2, 48 + (255 - 48) / 2, 48 + (255 - 48) / 2);
        assert!(beyond(&s, light) > 20);
        // The north wall, all of it beyond the line.
        run(&mut s, "graphics", json!({"view": section, "elements": {walls[2].to_string(): {"projection": {"color": [0, 0, 200]}}}}));
        let half = |c: u8| c + (255 - c) / 2;
        assert!(beyond(&s, Rgb(half(0), half(0), half(200))) > 5, "its own colour, in the category's halftone");
    }

    #[test]
    fn a_selected_element_seen_through_shows_its_tint() {
        use crate::view3d::{Image, Scene};
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "floor", json!({}));
        run(&mut s, "graphics", json!({"view": "{3D}", "categories": {"walls": {"transparency": 100}}}));
        let scene = Scene::new(&s.model);
        let cam = scene.fit(-45.0, 50.0, 320, 240);
        let look = Look::of(&s.model, s.model.default_3d().unwrap());
        let plain = scene.render_in(&cam, &[], &look);
        let tinted = scene.render_in(&cam, &[(walls[0], Rgb(37, 99, 235))], &look);
        let differing = |a: &Image, b: &Image| a.rgba.chunks(4).zip(b.rgba.chunks(4)).filter(|(x, y)| x != y).count();
        assert!(differing(&plain, &tinted) > 100, "a selected wall you can see through still shows it: {}", differing(&plain, &tinted));
        let other = scene.render_in(&cam, &[(walls[1], Rgb(37, 99, 235))], &look);
        assert!(differing(&tinted, &other) > 100, "each its own");
    }

    #[test]
    fn a_section_leaves_out_what_its_view_hides() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        let view = render::section_fit(&s.model, section, 800, 600);
        let d = render::section(&s.model, section, view);
        assert!(!owned(&d, walls[1]).is_empty() && d.prims.iter().any(|p| matches!(p, Prim::Fill { color, .. } if *color == POCHE)));
        run(&mut s, "graphics", json!({"view": section, "hide": ["walls"]}));
        let d = render::section(&s.model, section, view);
        assert!(owned(&d, walls[1]).is_empty() && owned(&d, walls[3]).is_empty());
        assert!(!d.prims.iter().any(|p| matches!(p, Prim::Fill { color, .. } if *color == POCHE)), "no poché left over");
        // And the picture beyond the line: nothing of the walls.
        let png = render::section_png(&s.model, section, view).unwrap();
        let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
        let dark = painted(&pm, |r, g, b| r < 100 && g < 100 && b < 100);
        assert!(dark < 3000, "{dark}: levels and a title, no walls");
        // A cut line weight of its own.
        run(&mut s, "graphics", json!({"view": section, "show": ["walls"], "categories": {"walls": {"cut": {"weight": 7}}}}));
        let d = render::section(&s.model, section, view);
        assert!(lines(&d, walls[1]).iter().any(|l| l.0 == 7));
    }

    #[test]
    fn a_sheet_prints_its_views_as_they_look() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "sheet", json!({"name": "Plans"}));
        run(&mut s, "place", json!({"sheet": "A101", "view": "Level 1"}));
        // The sheet and the viewport.
        let (sheet, vp) = (100006, 100007);
        let at = |s: &Session, p: P2| {
            let (v, (ox, oy)) = crate::sheet::frame(&s.model, vp).unwrap();
            let (x, y) = v.px(p);
            (x + ox, y + oy)
        };
        let colour = |s: &Session| {
            let d = crate::sheet::draw(&s.model, sheet).unwrap();
            let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
            let (x, y) = at(s, P2(4000.0, 0.0));
            let c = pm.pixel(x as u32, y as u32).unwrap();
            Rgb(c.red(), c.green(), c.blue())
        };
        assert_eq!(colour(&s), POCHE);
        run(&mut s, "graphics", json!({"view": 100000, "hide_elements": [walls[0]]}));
        assert_eq!(colour(&s), PAPER);
    }

    #[test]
    fn a_file_from_before_pens_opens_with_each_weight_the_nearest_pen() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "filter", json!({"name": "Long", "categories": ["walls"]}));
        run(
            &mut s,
            "graphics",
            json!({"view": 100000, "categories": {"walls": {"cut": {"weight": 7}, "projection": {"weight": 3}}},
                   "filters": [{"filter": "Long", "cut": {"weight": 10}}]}),
        );
        let now = s.model.to_json().unwrap();
        // Saved before pens, the same weights were pixels of a sheet's drawing, 5 to the mm.
        fn as_pixels(v: &mut Value) {
            match v {
                Value::Object(o) => {
                    for (k, v) in o.iter_mut() {
                        match (k.as_str(), v.as_u64()) {
                            ("weight", Some(7)) => *v = json!(1.25),
                            ("weight", Some(3)) => *v = json!(0.75),
                            ("weight", Some(10)) => *v = json!(1.75),
                            _ => as_pixels(v),
                        }
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(as_pixels),
                _ => {}
            }
        }
        let mut old: Value = serde_json::from_str(&now).unwrap();
        old["format"] = json!(3);
        as_pixels(&mut old);
        let (m, left_out) = crate::model::Model::read(&old.to_string()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(m.to_json().unwrap(), now);
    }

    #[test]
    fn graphics_that_make_no_sense_are_refused_saying_what_to_fix() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "sheet", json!({"name": "Plans"}));
        let before = s.model.clone();
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("graphics", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"hide": ["balloons"]}), "balloons");
        bad(json!({"view": "nowhere"}), "nowhere");
        bad(json!({"hide_elements": [9999]}), "9999");
        bad(json!({"hide_elements": [100006]}), "sheet");
        bad(json!({"categories": {"walls": {"cut": {"weight": 17}}}}), "a pen, a whole number from 0 (a hairline) to 16, not 17");
        bad(json!({"categories": {"walls": {"cut": {"weight": 2.5}}}}), "weight");
        bad(json!({"categories": {"walls": {"cut": {"weight": -1}}}}), "weight");
        bad(json!({"categories": {"walls": {"projection": {"weight": "heavy"}}}}), "heavy");
        bad(json!({"categories": {"walls": {"transparency": 101}}}), "transparency");
        bad(json!({"categories": {"walls": {"projection": {"dash": "wavy"}}}}), "wavy");
        bad(json!({"categories": {"walls": {"projection": {"color": [300, 0, 0]}}}}), "300");
        bad(json!({"categories": {"walls": {"projection": {"colour": [3, 0, 0]}}}}), "colour");
        bad(json!({"categories": {"balloons": {"halftone": true}}}), "balloons");
        bad(json!({"elements": {"abc": {"halftone": true}}}), "abc");
        bad(json!({"elements": {"9999": {"halftone": true}}}), "9999");
        bad(json!({"filters": [{"filter": "Nope"}]}), "Nope");
        bad(json!({"template": "Nope"}), "Nope");
        bad(json!({"hide": "walls"}), "hide");
        assert_eq!(*s.model, *before, "a refused command changes nothing");
        // Walls are drawn; levels in sections and grids and so on are categories too; sheets aren't.
        assert!(s.execute("graphics", &json!({"hide": ["sheets"]})).is_err());
        let _ = walls;
    }

    #[test]
    fn a_view_filter_picks_elements_by_rules_and_a_view_draws_them_its_own_way() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "modify", json!({"id": walls[0], "type": "Interior - 100mm"}));
        let r = run(
            &mut s,
            "filter",
            json!({"name": "Interior", "categories": ["walls"], "rules": [{"field": "Type", "op": "equals", "value": "Interior - 100mm"}]}),
        );
        assert_eq!((r["categories"].clone(), r["matches"].clone()), (json!(["wall"]), json!([walls[0]])));
        run(
            &mut s,
            "graphics",
            json!({"view": 100000, "filters": [{"filter": "Interior", "cut": {"color": [200, 0, 0], "fill": [250, 220, 220]}}]}),
        );
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[0]).iter().any(|l| l.1 == RED), "{:?}", lines(&d, walls[0]));
        assert!(lines(&d, walls[1]).iter().all(|l| l.1 != RED));
        assert_eq!(pixel(&d, P2(4000.0, 0.0)), Rgb(250, 220, 220));
        // Another view draws it as it always did.
        assert!(lines(&plan(&s, 100001), walls[0]).iter().all(|l| l.1 != RED));
        // Hidden by the filter alone.
        let view = plan(&s, 100000).view;
        run(&mut s, "graphics", json!({"view": 100000, "filters": [{"filter": "Interior", "hidden": true}]}));
        let d = render::draw(&s.model, 100000, view);
        assert!(owned(&d, walls[0]).is_empty() && !owned(&d, walls[1]).is_empty());
        assert_eq!(pixel(&d, P2(4000.0, 0.0)), PAPER);
        // A project parameter, as a schedule's filters read it; the filter follows the model.
        run(&mut s, "parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["walls"]}));
        run(&mut s, "modify", json!({"id": walls[1], "params": {"Fire Rating": 2}}));
        let r = run(
            &mut s,
            "filter",
            json!({"name": "Rated", "categories": ["wall"], "rules": [{"field": "Fire Rating", "op": "greater-or-equal", "value": 1}]}),
        );
        assert_eq!(r["matches"], json!([walls[1]]));
        run(&mut s, "parameter", json!({"name": "Fire Rating", "rename": "Fire Class"}));
        let r = run(&mut s, "filter", json!({"name": "Rated"}));
        assert_eq!(
            (r["rules"][0]["field"].as_str(), r["matches"].clone()),
            (Some("Fire Class"), json!([walls[1]])),
            "the rule follows the rename"
        );
        // Not a filter without its rules: one with none picks every element of its categories.
        let r = run(&mut s, "filter", json!({"name": "Walls", "categories": ["walls"]}));
        assert_eq!(r["matches"].as_array().unwrap().len(), 4);
        // The parameter is in use: it stays until the filter lets go of it.
        let e = s.execute("parameter", &json!({"name": "Fire Class", "delete": true})).unwrap_err();
        assert!(e.contains("Rated"), "{e}");
        run(&mut s, "filter", json!({"name": "Rated", "delete": true}));
        run(&mut s, "parameter", json!({"name": "Fire Class", "delete": true}));
    }

    #[test]
    fn filters_apply_in_order_the_first_prevailing_and_an_elements_own_beats_them() {
        let mut s = Session::new();
        let walls = house(&mut s);
        for (name, op, value) in [("A", "equals", "Generic - 200mm"), ("B", "contains", "200")] {
            run(&mut s, "filter", json!({"name": name, "categories": ["walls"], "rules": [{"field": "Type", "op": op, "value": value}]}));
        }
        let first = json!({"filter": "A", "cut": {"color": [200, 0, 0]}});
        let second = json!({"filter": "B", "cut": {"color": [0, 200, 0], "weight": 3}});
        run(&mut s, "graphics", json!({"view": 100000, "filters": [first, second]}));
        let d = plan(&s, 100000);
        assert!(lines(&d, walls[0]).contains(&(3, RED, None)), "the first one's colour, the second's weight: {:?}", lines(&d, walls[0]));
        run(&mut s, "graphics", json!({"view": 100000, "filters": [second, first]}));
        assert!(lines(&plan(&s, 100000), walls[0]).contains(&(3, Rgb(0, 200, 0), None)));
        run(&mut s, "graphics", json!({"view": 100000, "elements": {walls[0].to_string(): {"cut": {"color": [0, 0, 200]}}}}));
        assert!(lines(&plan(&s, 100000), walls[0]).contains(&(3, Rgb(0, 0, 200), None)), "its own colour, the filters' weight");
        // The category's override is the weakest, and a filter that hides hides, whatever the others do.
        run(&mut s, "graphics", json!({"view": 100000, "categories": {"walls": {"cut": {"color": [9, 9, 9], "dash": "dotted"}}}}));
        let lines = lines(&plan(&s, 100000), walls[1]);
        assert!(lines.contains(&(3, Rgb(0, 200, 0), Some(vec![2.0, 4.0]))), "{lines:?}");
        run(&mut s, "graphics", json!({"view": 100000, "filters": [first, {"filter": "B", "hidden": true}]}));
        assert!(owned(&plan(&s, 100000), walls[1]).is_empty());
        // A filter applies once, and in a section as in a plan.
        let e = s.execute("graphics", &json!({"filters": [first, first]})).unwrap_err();
        assert!(e.contains("twice"), "{e}");
    }

    #[test]
    fn view_filters_must_make_sense_and_when_one_goes_the_views_stop_applying_it() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let section = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("filter", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"categories": ["walls"]}), "name");
        bad(json!({"name": "X"}), "categories");
        bad(json!({"name": "X", "categories": []}), "categories");
        bad(json!({"name": "X", "categories": ["balloons"]}), "balloons");
        bad(json!({"name": "X", "categories": ["walls"], "rules": [{"field": "Nope", "op": "equals", "value": 1}]}), "Nope");
        bad(json!({"name": "X", "categories": ["walls", "rooms"], "rules": [{"field": "Type", "op": "equals", "value": "a"}]}), "Type");
        bad(json!({"name": "X", "categories": ["walls"], "rules": [{"field": "Length", "op": "contains", "value": "a"}]}), "Length");
        bad(json!({"name": "X", "categories": ["walls"], "rules": [{"field": "Length", "op": "greater", "value": "long"}]}), "Length");
        bad(json!({"name": "X", "categories": ["walls"], "rules": "all"}), "rules");
        bad(json!({"name": "Nope", "delete": true}), "Nope");
        run(
            &mut s,
            "filter",
            json!({"name": "Long", "categories": ["walls"], "rules": [{"field": "Length", "op": "greater", "value": 7000}]}),
        );
        let long = run(&mut s, "filter", json!({"name": "Long"}));
        assert_eq!(long["matches"], json!([walls[0], walls[2]]), "read back by name alone");
        for view in [json!(100000), json!(section)] {
            run(&mut s, "graphics", json!({"view": view, "filters": [{"filter": "Long", "hidden": true}]}));
        }
        assert!(owned(&plan(&s, 100000), walls[0]).is_empty());
        let r = run(&mut s, "filter", json!({"name": "Long", "delete": true}));
        assert_eq!(r["deleted"], true);
        assert!(!owned(&plan(&s, 100000), walls[0]).is_empty(), "no longer applied");
        assert_eq!(run(&mut s, "graphics", json!({"view": section}))["filters"], json!([]));
        let e = s.execute("graphics", &json!({"filters": [{"filter": "Long"}]})).unwrap_err();
        assert!(e.contains("Long"), "{e}");
    }

    #[test]
    fn a_view_template_holds_a_views_settings_for_other_views_to_follow() {
        let mut s = Session::new();
        house(&mut s);
        let up =
            run(&mut s, "wall", json!({"points": [[0, 0], [2000, 0]], "level": "Level 2", "height": 2500}))["ids"][0].as_u64().unwrap();
        let grid = run(&mut s, "grid", json!({"start": [-1000, 3000], "end": [9000, 3000]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["grids"], "categories": {"walls": {"cut": {"color": [200, 0, 0]}}}}));
        let r = run(&mut s, "template", json!({"name": "Presentation", "from": "Level 1"}));
        assert_eq!(
            r["controls"],
            json!(["categories", "filters", "range", "phase", "options", "scale", "detail", "style", "background_grid", "stairs", "links"])
        );
        assert_eq!((r["hidden"].clone(), r["categories"]["wall"]["cut"]["color"].clone()), (json!(["grid"]), json!([200, 0, 0])));
        assert!(!owned(&plan(&s, 100001), grid).is_empty() && lines(&plan(&s, 100001), up).iter().all(|l| l.1 != RED));
        run(&mut s, "graphics", json!({"view": "Level 2", "template": "Presentation"}));
        assert!(owned(&plan(&s, 100001), grid).is_empty(), "its grids are hidden by the template");
        assert!(lines(&plan(&s, 100001), up).iter().any(|l| l.1 == RED), "its walls are red by it");
        // Reading the view tells what is in force, and what controls it.
        let r = run(&mut s, "graphics", json!({"view": "Level 2"}));
        assert_eq!(
            (r["template"].clone(), r["hidden"].clone(), r["controlled"].clone()),
            (
                json!("Presentation"),
                json!(["grid"]),
                json!([
                    "categories",
                    "filters",
                    "range",
                    "phase",
                    "options",
                    "scale",
                    "detail",
                    "style",
                    "background_grid",
                    "stairs",
                    "links"
                ])
            )
        );
        // Change the template, and its views follow; the view it came from doesn't.
        run(&mut s, "template", json!({"name": "Presentation", "categories": {"walls": {"cut": {"color": [0, 0, 200]}}}}));
        assert!(lines(&plan(&s, 100001), up).iter().any(|l| l.1 == Rgb(0, 0, 200)));
        assert!(lines(&plan(&s, 100000), 100002).iter().any(|l| l.1 == RED));
        // What a template controls isn't the view's to change.
        let e = s.execute("graphics", &json!({"view": 100001, "hide": ["rooms"]})).unwrap_err();
        assert!(e.contains("Presentation"), "{e}");
        // It can control some of it: here its filters alone, and the view's categories are its own again.
        run(&mut s, "template", json!({"name": "Presentation", "controls": ["filters"]}));
        assert!(!owned(&plan(&s, 100001), grid).is_empty() && lines(&plan(&s, 100001), up).iter().all(|l| l.1 != RED));
        run(&mut s, "graphics", json!({"view": 100001, "hide": ["rooms"]}));
        assert_eq!(run(&mut s, "graphics", json!({"view": 100001}))["hidden"], json!(["room"]));
        // Following no more, a view has its own settings again.
        run(&mut s, "template", json!({"name": "Presentation", "controls": ["categories"]}));
        assert!(run(&mut s, "graphics", json!({"view": 100001, "template": null}))["template"].is_null());
        assert_eq!(run(&mut s, "graphics", json!({"view": 100001}))["hidden"], json!(["room"]));
    }

    #[test]
    fn a_template_is_for_a_kind_of_view_and_is_copied_and_renamed_as_revits_are() {
        let mut s = Session::new();
        house(&mut s);
        // Made from a view, it is for views of its kind; made from nothing, for the kind it says, or any.
        assert_eq!(run(&mut s, "template", json!({"name": "Plans", "from": "Level 1"}))["kind"], "plan");
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["levels"]}));
        assert_eq!(run(&mut s, "template", json!({"name": "Shaded", "from": "{3D}"}))["kind"], "3d");
        assert_eq!(run(&mut s, "template", json!({"name": "Cuts", "kind": "section", "detail": "fine"}))["kind"], "section");
        assert!(run(&mut s, "template", json!({"name": "Any", "controls": ["scale"]}))["kind"].is_null());
        let e = s.execute("template", &json!({"name": "Cuts", "kind": "sheet"})).unwrap_err();
        assert!(e.contains("plan, section or 3d"), "{e}");
        // Duplicate: a new one like another, everything it holds, under its own name.
        run(&mut s, "graphics", json!({"view": "Level 2", "template": "Plans"}));
        let copy = run(&mut s, "template", json!({"name": "Plans 2", "like": "Plans", "detail": "coarse"}));
        assert_eq!((copy["kind"].clone(), copy["detail"].clone(), copy["views"].clone()), (json!("plan"), json!("coarse"), json!([])));
        assert_eq!(s.model.view_templates["Plans 2"].controls, s.model.view_templates["Plans"].controls);
        let e = s.execute("template", &json!({"name": "Plans 3", "like": "Nope"})).unwrap_err();
        assert!(e.contains("Nope"), "{e}");
        // Rename: the views following it follow it under its new name.
        let r = run(&mut s, "template", json!({"name": "Plans", "rename": "Working Plans"}));
        assert_eq!((r["name"].clone(), r["views"].clone()), (json!("Working Plans"), json!([100001])));
        assert!(!s.model.view_templates.contains_key("Plans"));
        assert_eq!(run(&mut s, "graphics", json!({"view": "Level 2"}))["template"], "Working Plans");
        let e = s.execute("template", &json!({"name": "Working Plans", "rename": "Shaded"})).unwrap_err();
        assert!(e.contains("already"), "{e}");
        // It survives a file.
        let (back, left_out) = crate::model::Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(back.view_templates["Shaded"].kind, Some(super::ViewKind::ThreeD));
    }

    #[test]
    fn a_template_controls_a_plans_view_range_and_a_3d_views_settings() {
        let mut s = Session::new();
        house(&mut s);
        let r = run(&mut s, "template", json!({"name": "Low cut", "view_range": {"cut": 500, "top": 2000}, "controls": ["range"]}));
        assert_eq!(r["view_range"], json!({"top": 2000.0, "cut": 500.0, "bottom": 0.0, "depth": 0.0}));
        // The level's own range isn't in force while the template controls it, and stays what it was.
        run(&mut s, "modify", json!({"id": 100001, "view_range": {"cut": 1500}}));
        run(&mut s, "graphics", json!({"view": 100001, "template": "Low cut"}));
        let cut = |s: &Session, level| s.model.plan_range(level).cut;
        assert_eq!((cut(&s, 100000), cut(&s, 100001)), (1200.0, 3500.0));
        let e = s.execute("modify", &json!({"id": 100001, "view_range": {"cut": 1800}})).unwrap_err();
        assert!(e.contains("`Low cut`"), "{e}");
        run(&mut s, "graphics", json!({"view": 100001, "template": null}));
        assert_eq!(cut(&s, 100001), 4500.0);
        // A 3D view follows one as a plan does.
        run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["walls", "levels"]}));
        run(&mut s, "template", json!({"name": "Walls out", "from": "{3D}"}));
        run(&mut s, "sheet", json!({"name": "Views"}));
        run(&mut s, "place", json!({"sheet": "A101", "view": "{3D}", "scale": 200}));
        run(&mut s, "graphics", json!({"view": "{3D}", "reset": true, "template": "Walls out"}));
        let pm = picture(&mut s, "{3D}", "t");
        assert_eq!(painted(&pm, |r, g, b| (r, g, b) != (255, 255, 255)), 0);
    }

    #[test]
    fn a_template_controls_the_scale_detail_level_and_visual_style_of_the_views_that_follow_it() {
        use crate::graphics::{Detail, VisualStyle};
        use crate::render::View;
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "type": "Exterior - 300mm"}));
        // Level 2 is held at 1 : 100, coarse; a template made from it says so, and controls every group.
        run(&mut s, "scale", json!({"view": 100001, "scale": 100}));
        run(&mut s, "detail", json!({"view": 100001, "detail": "coarse"}));
        let r = run(&mut s, "template", json!({"name": "Plans", "from": 100001}));
        assert_eq!((r["scale"].clone(), r["detail"].clone(), r["visual_style"].clone()), (json!(100.0), json!("coarse"), json!("shaded")));
        for group in ["scale", "detail", "style"] {
            assert!(r["controls"].as_array().unwrap().contains(&json!(group)), "{group}: {r}");
        }
        // Level 1 follows it: its annotation and its detail are the template's, its own settings stay as they were.
        run(&mut s, "scale", json!({"view": 100000, "scale": 50}));
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        let k = |s: &Session| render::annotation(&s.model, 100000, view);
        let layered = |s: &Session| render::draw(&s.model, 100000, view).prims.len();
        let (alone, fine) = (k(&s), layered(&s));
        run(&mut s, "graphics", json!({"view": 100000, "template": "Plans"}));
        assert_eq!((alone, k(&s)), (1.0, 2.0), "1 : 100 at a tenth of a pixel to the mm is twice 1 : 50");
        assert!(layered(&s) < fine, "coarse draws less");
        let own = run(&mut s, "scale", json!({"view": 100000}));
        assert_eq!(own["scale"], 100.0, "it says what is in force");
        assert!(
            matches!(&s.model.elements[&100000], Element::Level(l) if l.graphics.scale == Some(50.0) && l.graphics.detail == Detail::Fine)
        );
        // It can't set what the template controls, and says so as the other groups do; nothing changes.
        let before = s.model.clone();
        for (id, p, says) in [
            ("scale", json!({"view": 100000, "scale": 20}), "scale"),
            ("detail", json!({"view": 100000, "detail": "medium"}), "detail level"),
            ("modify", json!({"id": 100000, "graphics": {"scale": 20}}), "scale"),
            ("modify", json!({"id": 100000, "graphics": {"detail": "medium"}}), "detail level"),
            ("modify", json!({"id": 100000, "graphics": {"style": "wireframe"}}), "visual style"),
        ] {
            let e = s.execute(id, &p).unwrap_err();
            assert!(e.contains("`Plans`") && e.contains(says) && e.contains("template: null"), "{p}: {e}");
        }
        assert_eq!(*s.model, *before);
        // Asking is fine, and so is what it leaves be: a template that controls only the scale leaves the detail level.
        run(&mut s, "template", json!({"name": "Plans", "controls": ["scale"]}));
        run(&mut s, "detail", json!({"view": 100000, "detail": "medium"}));
        assert_eq!(k(&s), 2.0);
        assert!(s.execute("scale", &json!({"view": 100000, "scale": 20})).is_err());
        // The template's own are set on it, and the views that follow it take the change at once.
        run(&mut s, "template", json!({"name": "Plans", "scale": 200, "detail": "fine", "visual_style": "wireframe"}));
        assert_eq!(k(&s), 4.0);
        let r = run(&mut s, "template", json!({"name": "Plans", "scale": 50}));
        assert_eq!((r["scale"].clone(), k(&s)), (json!(50.0), 1.0));
        for mut p in [
            json!({"scale": null}),
            json!({"scale": 0}),
            json!({"scale": 1e9}),
            json!({"scale": "1:50"}),
            json!({"detail": "huge"}),
            json!({"visual_style": "pretty"}),
        ] {
            p["name"] = json!("Plans");
            assert!(s.execute("template", &p).is_err(), "{p}");
        }
        // Followed, it can't be set; unfollowed, it can, and its own settings are what count.
        run(&mut s, "template", json!({"name": "Plans", "scale": 100, "controls": ["scale", "detail"]}));
        let e = s.execute("scale", &json!({"view": 100000, "scale": 50})).unwrap_err();
        assert!(e.contains("`Plans`"), "{e}");
        run(&mut s, "graphics", json!({"view": 100000, "template": null}));
        run(&mut s, "scale", json!({"view": 100000, "scale": 50}));
        assert_eq!(k(&s), 1.0, "1 : 50 at a tenth of a pixel to the mm is what is on screen");
        // A 3D view follows the visual style: wireframe in force while its own is shaded.
        run(&mut s, "visual_style", json!({"style": "wireframe"}));
        run(&mut s, "template", json!({"name": "Wire", "from": "{3D}"}));
        run(&mut s, "graphics", json!({"view": "{3D}", "reset": true, "template": "Wire"}));
        assert_eq!(Look::of_3d(&s.model).style(), VisualStyle::Wireframe);
        assert!(matches!(&s.model.elements[&s.model.default_3d().unwrap()], Element::View3D(v) if v.graphics.style == VisualStyle::Shaded));
        let e = s.execute("visual_style", &json!({"style": "hidden_line"})).unwrap_err();
        assert!(e.contains("`Wire`") && e.contains("visual style"), "{e}");
        run(&mut s, "template", json!({"name": "Wire", "visual_style": "hidden_line"}));
        assert_eq!(Look::of_3d(&s.model).style(), VisualStyle::HiddenLine);
        // A template that doesn't control a group lets the view keep its own.
        run(&mut s, "template", json!({"name": "Wire", "controls": ["categories"]}));
        assert_eq!(Look::of_3d(&s.model).style(), VisualStyle::Shaded);
        run(&mut s, "visual_style", json!({"style": "hidden_line"}));
        assert_eq!(Look::of_3d(&s.model).style(), VisualStyle::HiddenLine);
    }

    #[test]
    fn templates_must_make_sense_and_when_one_goes_its_views_keep_their_own_settings() {
        let mut s = Session::new();
        house(&mut s);
        run(&mut s, "sheet", json!({"name": "Plans"}));
        let mut bad = |p: Value, says: &str| {
            let e = s.execute("template", &p).unwrap_err();
            assert!(e.contains(says), "{p}: {e}");
        };
        bad(json!({"from": "Level 1"}), "name");
        bad(json!({"name": "T", "from": "nowhere"}), "nowhere");
        bad(json!({"name": "T", "from": 100006}), "sheet");
        bad(json!({"name": "T", "controls": ["layout"]}), "layout");
        bad(json!({"name": "T", "controls": "all"}), "controls");
        bad(json!({"name": "T", "view_range": {"cut": -5, "bottom": 10}}), "view range");
        bad(json!({"name": "T", "view_range": [1]}), "view_range");
        bad(json!({"name": "T", "hide_elements": [100002]}), "elements");
        bad(json!({"name": "T", "elements": {"100002": {"halftone": true}}}), "elements");
        bad(json!({"name": "T", "template": "U"}), "template");
        bad(json!({"name": "T", "hide": ["balloons"]}), "balloons");
        bad(json!({"name": "Nope", "delete": true}), "Nope");
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["rooms"]}));
        run(&mut s, "template", json!({"name": "T", "from": 100000}));
        run(&mut s, "graphics", json!({"view": 100001, "template": "T"}));
        let r = run(&mut s, "template", json!({"name": "T", "delete": true}));
        assert_eq!(r["deleted"], true);
        let g = run(&mut s, "graphics", json!({"view": 100001}));
        assert!(g["template"].is_null() && g["controlled"] == json!([]));
        assert_eq!(run(&mut s, "graphics", json!({"view": 100000}))["hidden"], json!(["room"]), "a view's own settings stay");
        let e = s.execute("graphics", &json!({"view": 100001, "template": "T"})).unwrap_err();
        assert!(e.contains('T'), "{e}");
    }

    #[test]
    fn modify_reaches_a_views_graphics_and_the_model_checks_what_it_leaves() {
        let mut s = Session::new();
        house(&mut s);
        let room = run(&mut s, "room", json!({"point": [4000, 3000], "name": "Living"}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": 100000, "graphics": {"categories": {"room": {"hidden": true}}}}));
        assert!(owned(&plan(&s, 100000), room).is_empty());
        let before = s.model.clone();
        for (patch, says) in [
            (json!({"categories": {"balloon": {"hidden": true}}}), "balloon"),
            (json!({"categories": {"wall": {"cut": {"weight": 500}}}}), "weight"),
            (json!({"categories": {"wall": {"transparency": 120}}}), "transparency"),
            (json!({"filters": [{"filter": "Nope"}]}), "Nope"),
            (json!({"template": "Nope"}), "Nope"),
            (json!({"elements": {"x": {"hidden": true}}}), "x"),
        ] {
            let e = s.execute("modify", &json!({"id": 100000, "graphics": patch})).unwrap_err();
            assert!(e.contains(says), "{patch}: {e}");
        }
        assert_eq!(*s.model, *before, "a refused modify changes nothing");
        // And the way back: null takes the override away, and what's left is a plan as it was.
        run(&mut s, "modify", json!({"id": 100000, "graphics": {"categories": {"room": null}}}));
        assert!(!owned(&plan(&s, 100000), room).is_empty());
        assert!(plan_graphics_default(&s));
    }

    fn plan_graphics_default(s: &Session) -> bool {
        matches!(s.model.elements.get(100000), Some(Element::Level(l)) if l.graphics.is_default())
    }

    #[test]
    fn a_views_graphics_are_saved_with_the_project_and_read_back() {
        let mut s = Session::new();
        house(&mut s);
        run(
            &mut s,
            "graphics",
            json!({"view": 100000, "hide": ["rooms"], "hide_elements": [100002], "categories": {"walls": {"cut": {"fill": [1, 2, 3], "weight": 5}}}}),
        );
        let path = std::env::temp_dir().join(format!("bimcraft-gfx-{}.bimcraft", std::process::id()));
        run(&mut s, "save", json!({"path": path.to_str().unwrap()}));
        let mut t = Session::new();
        run(&mut t, "open", json!({"path": path.to_str().unwrap()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(t.model, s.model);
        let Some(Element::Level(l)) = t.model.elements.get(100000) else { panic!("level") };
        assert!(l.graphics.hides("room") && l.graphics.elements.get(&t.model.guid(100002)).is_some_and(|o| o.hidden));
        // Reading a view's settings changes nothing.
        let r = run(&mut t, "graphics", json!({"view": 100000}));
        assert_eq!(r["hidden"], json!(["room"]));
        assert_eq!(r["categories"]["wall"]["cut"], json!({"fill": [1, 2, 3], "weight": 5}));
    }
}
