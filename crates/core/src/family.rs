//! Families: BIMCraft's own parametric components (never Autodesk's `.rfa`). A family has
//! parameters, types that set its type parameters, and forms, each a profile swept across a
//! sketch plane and sized by the parameters; a component places one of its types. Formulas read
//! as Revit's do: `Width / 2`, `if(Depth > 600, 4, 2)`.

use bimcraft_i18n::{msg, ui_msg};

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::csg;
use crate::font;
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{MAX_COORD, MAX_TEXT};
use crate::units::{FOOT, INCH};
use crate::view3d::{P3, add, cross, dot, mul};

pub mod annotation;
mod bounds;
pub mod clipboard;
pub mod code;
pub mod connector_section;
pub mod constraints;
pub mod cutting;
mod drill;
#[cfg(test)]
mod drill_tests;
pub mod elevation;
pub mod faces;
pub mod forms;
pub mod groups;
pub mod handles;
mod host_faces;
mod imperial;
pub mod join;
pub(crate) mod kernel;
#[cfg(test)]
mod kernel_tests;
pub mod linework;
pub mod nested;
pub mod options;
mod origin;
mod paint;
mod parameter_values;
pub use parameter_values::{Currency, multiline};
mod planes;
pub mod profile;
pub mod purge;
pub(crate) mod reload;
pub mod revision_table;
pub mod route;
pub mod select;
mod silhouette;
pub mod sketch;
pub mod styles;
pub mod suggest;
pub mod title_block;
pub mod truss;
mod validate;
pub mod views;
pub mod visibility;

#[cfg(test)]
pub(crate) use drill::with_budget as with_drill_budget;
use kernel::{FormKernel, MeshKernel};
pub(crate) use validate::check_family_edits;

pub mod fineness;
pub use fineness::Fineness;
pub use imperial::say_lengths;

pub use constraints::{
    DimKind, DimRef, DimView, Extent, FamilyDimension, MAX_DIMENSIONS, MAX_SWING, Pivot, PivotAt, PivotFrom, PivotMark, PivotPoint,
    Pivoted, Spot, Unsat,
};
pub use faces::FormFace;
pub use host_faces::{HOST_EXTERIOR, HOST_INTERIOR, HostFace};
pub use nested::{Keep, NestedFamily, NestedInstance};
pub use options::{MAX_OMNICLASS, OPTION_KEYS, OmniClass};
pub use origin::PlacedOrigin;
pub use paint::unread_paint;
pub use profile::{PROFILE_SKETCH, PROFILE_TEMPLATES};
pub use visibility::Visibility;

/// A nested cutter that reaches any copy makes the co-repeated implicit cuts use the mesh path.
fn nested_reaches_body(
    solid: &Piece,
    form: (usize, usize),
    repeat: Option<&groups::Repeat>,
    nested: &[nested::HostCutter],
    profiles: &mut drill::Profiles<'_, '_>,
    cuts: &mut csg::Meter,
) -> Result<bool, String> {
    if nested.is_empty() {
        return Ok(false);
    }
    let Some(profile) = profiles.region(form) else { return Ok(false) };
    let mut profile = nested::HostProfile::new(Some(profile));
    cuts.spend(solid.tris.len() * 3)?;
    let bounds = csg::bounds(&solid.tris);
    let places = repeat.map_or(&[groups::Item::ONLY][..], |repeat| repeat.items.as_slice());
    for place in places {
        let moved = if repeat.is_some() {
            cuts.spend(8)?;
            place.place.bounds(bounds)
        } else {
            bounds
        };
        cuts.spend(nested.len())?;
        for tool in nested {
            if !csg::bounds_miss(moved, tool.mesh.bounds) && profile.reaches(tool, Some(&place.place), cuts)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// A resolved model line and its project subcategory.
pub type TaggedModelLine = ([[f64; 3]; 2], Option<&'static str>);

/// A model line before a project's view applies its visibility settings.
pub type ModelLinePart = ([[f64; 3]; 2], Option<Visibility>, Option<&'static str>);

/// Whether a model line with Visibility Settings `vis` (none: shown everywhere) is drawn in a plan (`plan`) or any view, at
/// `detail`; at any detail level when `detail` is none. Never in a plan's projection when it is only shown when cut.
pub fn model_line_shown(vis: Option<Visibility>, detail: Option<crate::graphics::Detail>, plan: bool) -> bool {
    match (vis, detail) {
        (Some(v), Some(d)) => v.at(d) && (!plan || v.plan) && !v.only_when_cut,
        (Some(v), None) => !plan || v.plan,
        (None, _) => true,
    }
}

pub use planes::{
    CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, DATUMS, Face, Frame, MAX_LINES, MAX_PLANES, ModelLine, PlaneRef, Planes, REF_LEVEL, RefLine,
    RefPlane, Reference, datums,
};
pub use planes::{keep_planes, keep_ref_lines};
pub use sketch::keep_forms;

/// What a family is: how IFC names its components; a door or a window is hosted in a wall, which
/// its `Width` and `Height` open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    #[default]
    Furniture,
    Casework,
    /// A sanitary fixture: a basin, a WC, a sink, a shower.
    Plumbing,
    /// A floor drain.
    Drain,
    /// An elbow, a tee: what joins pipes, a component with a connector at each end.
    PipeFitting,
    /// A valve, a cleanout.
    PipeAccessory,
    /// An elbow, a tee, a transition: what joins ducts.
    #[serde(rename = "ductfitting")]
    DuctFitting,
    /// A damper, a duct silencer.
    #[serde(rename = "ductaccessory")]
    DuctAccessory,
    /// A cable tray's bend, tee or cross.
    #[serde(rename = "cabletrayfitting")]
    CableTrayFitting,
    /// A conduit's bend, tee or box.
    #[serde(rename = "conduitfitting")]
    ConduitFitting,
    /// A distribution board.
    Equipment,
    /// A power outlet (tomada).
    Outlet,
    /// A light switch (interruptor).
    Switch,
    /// A lightning air terminal (captor).
    AirTerminal,
    /// An earthing electrode (haste de aterramento).
    Earthing,
    /// An earthing inspection box (caixa de inspeção).
    InspectionBox,
    Lighting,
    Generic,
    /// A data outlet (ponto de dados).
    DataOutlet,
    /// A voice outlet (ponto de voz).
    VoiceOutlet,
    /// A patch panel.
    PatchPanel,
    /// A rack.
    Rack,
    /// A plant: a tree, a shrub, a bed of perennials. Its types' parameters are a plant's, from the plant database
    /// ([`crate::plants`]).
    Planting,
    /// What stands on a site and is no building: a bench, a bollard, a bin, a boulder.
    Site,
    /// An architectural column: a porch post, a decorative one, a cladding. It stands from its level up to another (`Component::top_level`),
    /// or as tall as its own `Height`, which its levels set; the `column` command places it.
    Column,
    /// A column that bears, as a component: it stands on its level as tall as its own parameters say, held to no other.
    StructuralColumn,
    /// A beam, a joist, a truss: Revit's Structural Framing.
    Beam,
    /// What heats, cools and ventilates: a boiler, a radiator, a heat pump, a chimney.
    Mechanical,
    /// What is fixed or stands ready for a use of its own: a kitchen appliance, a ladder, a grab rail, a treadmill.
    Specialty,
    /// A television, a loudspeaker.
    AudioVisual,
    /// A fire extinguisher, a hose reel.
    FireProtection,
    /// A smoke detector, a call point.
    FireAlarm,
    /// What gives a drawing its scale and is no part of the building: a car, a bicycle.
    Entourage,
    /// An irrigation sprinkler: a spray, a rotor, an impact head, a bubbler or a drip emitter, its arc and radius instance
    /// values ([irrigation](../../../docs/areas/irrigation.md)).
    #[serde(rename = "irrigationsprinkler")]
    IrrigationSprinkler,
    /// An irrigation valve: a zone valve, a master valve, a valve box holding valves, a quick coupler, a backflow preventer.
    #[serde(rename = "irrigationvalve")]
    IrrigationValve,
    /// What a duct, a pipe, a tray or a unit hangs by from the structure over it ([`crate::hangers`]).
    Hanger,
    Door,
    Window,
    /// A two-dimensional annotation family: lines, fills, text and labels in millimetres, placed on a sheet or a flat
    /// view and never built into the model.
    Annotation,
    /// A title block: a sheet's paper, two-dimensional as an annotation family is, each type a paper (`title_block.rs`).
    #[serde(rename = "title_block")]
    TitleBlock,
    /// A profile: a flat cross-section and nothing else (`profile.rs`), closed loops in its own x and y, mm, around its
    /// origin, which whatever sweeps it places on its path. The host's face lies along y and the shape stands out toward +x.
    /// It is never placed, built or drawn by itself.
    Profile,
    /// A baluster or a newel (`railings/uprights.rs`): what a railing type's posts and balusters are shaped by, standing on
    /// its origin with its x along the railing, its `Height` parameter set by the railing. Never placed by itself.
    Baluster,
    /// A truss's webs, drawn flat (`truss.rs`): a truss type names it, and the roof over a truss gives the rest. Never placed by
    /// itself.
    Truss,
}

/// Whether a family's millimetres are its paper's or the model's: what `scale_with_view` chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Space {
    /// A component's: millimetres in the model.
    Model,
    /// An annotation family's: the `scale_with_view` option says which.
    Annotation,
}

impl Category {
    /// The categories a component may be of (a door's or a window's family is placed in a wall), in the order an import reads
    /// them; not a column's, whose products an import reads as columns.
    pub const PLACED: [Category; 26] = [
        Category::Furniture,
        Category::Plumbing,
        Category::Drain,
        Category::PipeFitting,
        Category::PipeAccessory,
        Category::DuctFitting,
        Category::DuctAccessory,
        Category::CableTrayFitting,
        Category::ConduitFitting,
        Category::Equipment,
        Category::Outlet,
        Category::Switch,
        Category::AirTerminal,
        Category::Earthing,
        Category::InspectionBox,
        Category::Lighting,
        Category::Generic,
        Category::DataOutlet,
        Category::VoiceOutlet,
        Category::PatchPanel,
        Category::Rack,
        Category::Planting,
        Category::Site,
        Category::IrrigationSprinkler,
        Category::IrrigationValve,
        Category::Hanger,
    ];

    /// The categories a component may be of beside [`Category::PLACED`]'s, which an IFC import doesn't sort products into: it
    /// reads their classes as a column or a beam of its own, else as a generic family that remembers its class.
    pub const SORTED: [Category; 9] = [
        Category::Column,
        Category::StructuralColumn,
        Category::Beam,
        Category::Mechanical,
        Category::Specialty,
        Category::AudioVisual,
        Category::FireProtection,
        Category::FireAlarm,
        Category::Entourage,
    ];

    /// Whether a section cuts a family of it, poché where its plane passes through a form: what is built into the
    /// building (a door, a window, casework, equipment, a generic model) is; what stands in a room or on a wall (furniture,
    /// fixtures, devices, light fittings) is shown beyond the line and never cut.
    pub fn cut(self) -> bool {
        matches!(
            self,
            Category::Door
                | Category::Window
                | Category::Casework
                | Category::Generic
                | Category::Equipment
                | Category::Rack
                | Category::Column
                | Category::StructuralColumn
                | Category::Beam
                | Category::PipeFitting
                | Category::PipeAccessory
                | Category::DuctFitting
                | Category::DuctAccessory
                | Category::CableTrayFitting
                | Category::ConduitFitting
                | Category::IrrigationValve
        )
    }

    /// The carrier whose runs a family of it joins or sits in, for a fitting's or an accessory's: its connectors take their
    /// run's domain, and a network goes through it.
    pub fn fitting_of(self) -> Option<crate::routing::Carrier> {
        use crate::routing::Carrier;
        match self {
            Category::PipeFitting | Category::PipeAccessory | Category::IrrigationValve => Some(Carrier::Pipe),
            Category::DuctFitting | Category::DuctAccessory => Some(Carrier::Duct),
            Category::CableTrayFitting => Some(Carrier::CableTray),
            Category::ConduitFitting => Some(Carrier::Conduit),
            _ => None,
        }
    }

    /// How IFC writes a component of it: the product's class, its predefined type, and the object type a proxy carries where
    /// the class has no home for it (IFC4 has no lightning protection).
    pub fn ifc(self) -> (&'static str, &'static str, Option<&'static str>) {
        const OPEN: &str = ".NOTDEFINED.";
        match self {
            Category::Furniture | Category::Casework => ("IFCFURNITURE", OPEN, None),
            Category::Plumbing => ("IFCSANITARYTERMINAL", OPEN, None),
            Category::Drain => ("IFCWASTETERMINAL", ".FLOORTRAP.", None),
            Category::PipeFitting => ("IFCPIPEFITTING", OPEN, None),
            Category::PipeAccessory => ("IFCVALVE", OPEN, None),
            Category::DuctFitting => ("IFCDUCTFITTING", OPEN, None),
            // A duct's accessory is most often a damper; IFC4 has a class for each kind (a silencer, a filter), none for all.
            Category::DuctAccessory => ("IFCDAMPER", OPEN, None),
            Category::CableTrayFitting => ("IFCCABLECARRIERFITTING", OPEN, None),
            // IFC4 writes a conduit's fittings as a tray's, cable carrier fittings: the object type tells them apart.
            Category::ConduitFitting => ("IFCCABLECARRIERFITTING", ".USERDEFINED.", Some("ConduitFitting")),
            Category::Equipment => ("IFCELECTRICDISTRIBUTIONBOARD", ".DISTRIBUTIONBOARD.", None),
            Category::Outlet => ("IFCOUTLET", ".POWEROUTLET.", None),
            Category::Switch => ("IFCSWITCHINGDEVICE", ".TOGGLESWITCH.", None),
            // IFC4 and IFC4X3 have no class for lightning protection: a proxy of an object type a reader can filter on.
            Category::DataOutlet => ("IFCOUTLET", ".DATAOUTLET.", None),
            Category::VoiceOutlet => ("IFCOUTLET", ".TELEPHONEOUTLET.", None),
            Category::PatchPanel => ("IFCCOMMUNICATIONSAPPLIANCE", ".NETWORKAPPLIANCE.", None),
            Category::Rack => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some(msg!("Rack"))),
            Category::AirTerminal => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some("LightningTerminal")),
            Category::Earthing => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some("EarthingRod")),
            Category::InspectionBox => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some("InspectionBox")),
            Category::Lighting => ("IFCLIGHTFIXTURE", OPEN, None),
            // IFC4 has no planting among a geographic element's types (IFC4.3 has VEGETATION): user-defined, of an object
            // type a reader can filter on. What stands on a site is furniture of no listed kind.
            Category::Planting => ("IFCGEOGRAPHICELEMENT", ".USERDEFINED.", Some("Planting")),
            Category::Site => ("IFCFURNITURE", OPEN, None),
            Category::Column | Category::StructuralColumn => ("IFCCOLUMN", ".COLUMN.", None),
            Category::Beam => ("IFCBEAM", ".BEAM.", None),
            Category::Mechanical => ("IFCUNITARYEQUIPMENT", OPEN, None),
            Category::Specialty => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some("SpecialtyEquipment")),
            Category::AudioVisual => ("IFCAUDIOVISUALAPPLIANCE", OPEN, None),
            Category::FireProtection => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some("FireProtection")),
            Category::FireAlarm => ("IFCSENSOR", OPEN, None),
            Category::Entourage => ("IFCBUILDINGELEMENTPROXY", ".USERDEFINED.", Some("Entourage")),
            // IFC4 has no irrigation head: a flow terminal (a class with no predefined type) of an object type a reader can
            // filter on; a valve is a valve, told from a pipe accessory by its object type.
            Category::IrrigationSprinkler => ("IFCFLOWTERMINAL", "", Some("IrrigationSprinkler")),
            Category::IrrigationValve => ("IFCVALVE", OPEN, Some("IrrigationValve")),
            // IFC4 has no hanger among a discrete accessory's types: user-defined, of an object type a reader can filter on.
            Category::Hanger => ("IFCDISCRETEACCESSORY", ".USERDEFINED.", Some("Hanger")),
            Category::Generic | Category::Door | Category::Window => ("IFCBUILDINGELEMENTPROXY", OPEN, None),
            // Annotation is no product and never reaches IFC, and a baluster family is written as its railing's part; the empty class says so where a caller asks.
            Category::Annotation | Category::TitleBlock | Category::Profile | Category::Baluster | Category::Truss => ("", "", None),
        }
    }

    /// The kinds a family of it may say it is, each with the predefined type IFC writes a component of that kind with, the
    /// category's own where it has none. A kind says which fixture or fitting it is, by the names the sizing commands count
    /// fixtures by (`drain_size`'s and `water_size`'s `wc`, `lav`…), so a WC reaches IFC as a toilet pan, not as a sanitary
    /// terminal of no type. Where two kinds share a predefined type, reading it back gives the first.
    pub fn kinds(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Category::Plumbing => &[
                ("wc", ".TOILETPAN."),
                ("lav", ".WASHHANDBASIN."),
                ("sink", ".SINK."),
                ("laundry", ".SINK."),
                ("shower", ".SHOWER."),
                ("bath", ".BATH."),
                ("bidet", ".BIDET."),
                ("urinal", ".URINAL."),
            ],
            Category::Drain => &[("floor_drain", ".FLOORTRAP."), ("floor_waste", ".FLOORWASTE."), ("roof_drain", ".ROOFDRAIN.")],
            // A pipe's and a duct's fittings share IFC4's predefined types.
            Category::PipeFitting | Category::DuctFitting => &[
                ("bend", ".BEND."),
                ("tee", ".JUNCTION."),
                ("wye", ".JUNCTION."),
                ("cross", ".JUNCTION."),
                ("transition", ".TRANSITION."),
                ("coupling", ".CONNECTOR."),
                ("cap", ".EXIT."),
                ("tap", ".JUNCTION."),
            ],
            // A cable carrier fitting's: IFC4 has a tee and a cross of its own, and calls a transition a reducer; it has no
            // coupling and no cap, which go out as NOTDEFINED (read back as the first of them, a coupling).
            Category::CableTrayFitting | Category::ConduitFitting => &[
                ("bend", ".BEND."),
                ("tee", ".TEE."),
                ("wye", ".TEE."),
                ("cross", ".CROSS."),
                ("transition", ".REDUCER."),
                ("coupling", ".NOTDEFINED."),
                ("cap", ".NOTDEFINED."),
            ],
            Category::IrrigationSprinkler => &[("spray", ""), ("rotor", ""), ("impact", ""), ("bubbler", ""), ("drip_emitter", "")],
            Category::IrrigationValve => &[
                ("zone_valve", ".ISOLATING."),
                ("master_valve", ".SAFETYCUTOFF."),
                ("valve_box", ".USERDEFINED."),
                ("quick_coupler", ".DRAWOFFCOCK."),
                ("backflow", ".DOUBLECHECK."),
            ],
            // How it holds what hangs, which IFC4 has no type for.
            Category::Hanger => &[("trapeze", ".USERDEFINED."), ("clevis", ".USERDEFINED."), ("rod", ".USERDEFINED.")],
            _ => &[],
        }
    }

    /// The kind of it an IFC product of predefined type `predefined` (as the file spells it, without the dots) is, if one is.
    pub fn kind_of(self, predefined: Option<&str>) -> Option<&'static str> {
        // Every kind of hanger is written the same, so a file says none: one wrongly told a trapeze would be hung under a duct.
        let p = predefined.filter(|_| self != Category::Hanger)?;
        self.kinds().iter().find(|(_, t)| t.trim_matches('.') == p).map(|(k, _)| *k)
    }

    /// Whether a device of it draws or switches a load, so its family should hold a connector that says how much.
    pub fn electrical_device(self) -> bool {
        matches!(self, Category::Lighting | Category::Outlet | Category::Switch)
    }

    /// The classes other tools write a product of it as, besides the one BIMCraft does.
    fn classes(self) -> &'static [&'static str] {
        match self {
            Category::Furniture => &["IFCFURNISHINGELEMENT", "IFCSYSTEMFURNITUREELEMENT"],
            // IFC4.3's board, which BIMCraft writes there too.
            Category::Equipment => &["IFCDISTRIBUTIONBOARD"],
            _ => &[],
        }
    }

    /// Every IFC class a component may be read from.
    pub fn read_classes() -> Vec<&'static str> {
        Category::PLACED.into_iter().flat_map(|c| std::iter::once(c.ifc().0).chain(c.classes().iter().copied())).collect()
    }

    /// The category an IFC product of `class` is, from its predefined type `kind` (as the file spells it, without the dots) and
    /// its object type: the one that names the object type, else the one whose predefined type it is, else the class's first.
    pub fn from_ifc(class: &str, kind: Option<&str>, object_type: Option<&str>) -> Option<Category> {
        Category::PLACED
            .into_iter()
            .filter(|c| {
                let (own, _, object) = c.ifc();
                (own == class || c.classes().contains(&class)) && (object.is_none() || object == object_type)
            })
            .fold(None, |best: Option<(Category, u8)>, c| {
                let (_, predefined, object) = c.ifc();
                let score = 2 * u8::from(object.is_some()) + u8::from(Some(predefined.trim_matches('.')) == kind);
                // Strictly better, so a tie goes to the first.
                if best.is_none_or(|(_, s)| score > s) { Some((c, score)) } else { best }
            })
            .map(|(c, _)| c)
    }

    /// Whether a family of it stands in a wall: a door's or a window's, drawn in the opening's own axes (x along
    /// the wall from the opening's middle, y across it toward the wall's left, z up from its sill).
    pub fn hosted(self) -> bool {
        matches!(self, Category::Door | Category::Window)
    }

    /// The category views and Object Styles know a family of it by: `door` and `window` for the hosted ones, else its
    /// components' ([`crate::graphics::component_category`]).
    pub fn graphics_category(self) -> &'static str {
        match self {
            Category::Door => "door",
            Category::Window => "window",
            Category::Annotation | Category::TitleBlock => "annotation",
            other => crate::graphics::component_category(other).unwrap_or(crate::graphics::COMPONENT),
        }
    }

    /// Whether it is a two-dimensional annotation family (Generic Annotation) rather than a component.
    pub fn is_annotation(self) -> bool {
        self == Category::Annotation
    }

    /// Whether a family of it is placed in a view as an `Annotation` element: a Generic Annotation, of paper's size or, as a
    /// detail item, of the model's ([`Family::is_detail_item`]).
    pub fn is_symbol(self) -> bool {
        self == Category::Annotation
    }

    /// Whether a family of it is two-dimensional, drawn in a plan of its own: an annotation family or a title block. Only
    /// an annotation family is placed as a heading or a tag; a detail item's millimetres are the model's
    /// ([`Family::space`]).
    pub fn is_paper(self) -> bool {
        matches!(self, Category::Annotation | Category::TitleBlock)
    }
}

/// What a hosted family reads of its wall: the thickness, mm, in formulas.
pub const WALL: &str = "Wall Thickness";
/// A wall as thick as this is assumed where a hosted family is built without one: 200 mm.
pub const DEFAULT_WALL: f64 = 200.0;

/// The wall a door's or a window's `values` stand in: its `Wall Thickness`, else [`DEFAULT_WALL`].
fn wall_of(values: &BTreeMap<String, Val>) -> f64 {
    match values.get(WALL) {
        Some(Val::Number(t)) => *t,
        _ => DEFAULT_WALL,
    }
}
/// The parameters that open a hosted family's wall: its width and its height, and the height of its sill.
pub const WIDTH: &str = msg!("Width");
pub const HEIGHT: &str = msg!("Height");
pub const SILL: &str = ui_msg!("Sill Height");
/// The area a family's host-cutting voids take from its host, as its values hold it, mm²: a straight extrusion's
/// volume over its sweep, as its profile measures. Schedules show it in m², as an area.
pub const OPENING_AREA: &str = msg!("Opening Area");

/// The instance lengths, mm, that move a family's plan symbols off its component's point, in the component's own axes (x along
/// it, y to its left), so they turn with it and y flips when it is mirrored: its forms, connectors and point stay. Only a family
/// that has a parameter by the name is moved by it; the symbol sets give every family both ([`crate::symbol_set`]).
pub const SYMBOL_OFFSET_X: &str = "Symbol Offset X";
pub const SYMBOL_OFFSET_Y: &str = "Symbol Offset Y";

/// How far `values` move a family's plan symbols ([`SYMBOL_OFFSET_X`], [`SYMBOL_OFFSET_Y`]): nothing where it has no such
/// parameter, or one that holds words; an error for a distance past [`MAX_COORD`], as for any of its symbols' points.
pub fn symbol_offset(values: &BTreeMap<String, Val>) -> Result<P2, String> {
    let along = |name: &str| match values.get(name) {
        Some(Val::Number(x)) if x.is_finite() && x.abs() <= MAX_COORD => Ok(*x),
        Some(Val::Number(x)) => Err(format!("`{name}` is {x} mm: give a distance of at most {MAX_COORD} mm either way")),
        _ => Ok(0.0),
    };
    Ok(P2(along(SYMBOL_OFFSET_X)?, along(SYMBOL_OFFSET_Y)?))
}

/// What a parameter holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Length,
    Number,
    Angle,
    YesNo,
    Material,
    /// Words, up to [`MAX_TEXT`] characters: no formula reads them, and none works them out.
    Text,
    MultilineText,
    Image,
    Currency,
    /// A whole number; a formula's result is rounded half away from zero.
    Integer,
    /// Square millimetres, as a formula over lengths in mm works it out; schedules and labels show m².
    Area,
    /// Cubic millimetres; schedules and labels show m³.
    Volume,
    /// A web address, up to [`MAX_URL`] characters on one line: text, as [`Kind::Text`] is.
    Url,
    /// A type of a family of the category its parameter's `of` names, which the family nests (T24): `{"family", "type"}`, or
    /// none. A nested instance labelled with it shows that family's type.
    FamilyType,
    /// Watts, as a cooling capacity; schedules and labels show kW, or Btu/h in feet and inches.
    Power,
    /// Cubic metres per hour; schedules and labels show m³/h, or cfm in feet and inches.
    Airflow,
}

impl Kind {
    /// Whether its values are words (a material's name, text, a URL, a family type), which no formula reads or works out.
    pub fn text(self) -> bool {
        matches!(self, Kind::Material | Kind::Text | Kind::MultilineText | Kind::Image | Kind::Url | Kind::FamilyType)
    }

    /// What it holds, as messages say: `a length`, `text`.
    pub fn said(self) -> &'static str {
        match self {
            Kind::Length => "a length",
            Kind::Number => "a number",
            Kind::Angle => "an angle",
            Kind::YesNo => "yes or no",
            Kind::Material => "a material",
            Kind::Text => "text",
            Kind::MultilineText => "multiline text",
            Kind::Image => "an image",
            Kind::Currency => "a currency amount",
            Kind::Integer => "a whole number",
            Kind::Area => "an area",
            Kind::Volume => "a volume",
            Kind::Url => "a URL",
            Kind::FamilyType => "a family type",
            Kind::Power => "a power",
            Kind::Airflow => "an airflow",
        }
    }
}

/// The heading a parameter is listed under, as Revit's "group parameter under" sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    Constraints,
    Construction,
    Dimensions,
    Graphics,
    IdentityData,
    MaterialsAndFinishes,
    Text,
    Visibility,
    Electrical,
    Mechanical,
    Plumbing,
    Structural,
    Data,
    Other,
}

impl Group {
    /// Every group, in the order a palette lists them.
    pub const ALL: [Group; 14] = [
        Group::Constraints,
        Group::Construction,
        Group::Graphics,
        Group::MaterialsAndFinishes,
        Group::Dimensions,
        Group::IdentityData,
        Group::Text,
        Group::Visibility,
        Group::Electrical,
        Group::Mechanical,
        Group::Plumbing,
        Group::Structural,
        Group::Data,
        Group::Other,
    ];

    /// Its heading, in English: an interface translates it.
    pub fn label(self) -> &'static str {
        match self {
            Group::Constraints => ui_msg!("Constraints"),
            Group::Construction => ui_msg!("Construction"),
            Group::Dimensions => ui_msg!("Dimensions"),
            Group::Graphics => ui_msg!("Graphics"),
            Group::IdentityData => ui_msg!("Identity Data"),
            Group::MaterialsAndFinishes => ui_msg!("Materials and Finishes"),
            Group::Text => ui_msg!("Text"),
            Group::Visibility => ui_msg!("Visibility"),
            Group::Electrical => ui_msg!("Electrical"),
            Group::Mechanical => ui_msg!("Mechanical"),
            Group::Plumbing => ui_msg!("Plumbing"),
            Group::Structural => ui_msg!("Structural"),
            Group::Data => ui_msg!("Data"),
            Group::Other => ui_msg!("Other"),
        }
    }
}

impl Group {
    /// Its name in a file and a command, as serde writes it (`identity-data`).
    pub fn key(self) -> &'static str {
        match self {
            Group::Constraints => "constraints",
            Group::Construction => "construction",
            Group::Dimensions => "dimensions",
            Group::Graphics => "graphics",
            Group::IdentityData => "identity-data",
            Group::MaterialsAndFinishes => "materials-and-finishes",
            Group::Text => "text",
            Group::Visibility => "visibility",
            Group::Electrical => "electrical",
            Group::Mechanical => "mechanical",
            Group::Plumbing => "plumbing",
            Group::Structural => "structural",
            Group::Data => "data",
            Group::Other => "other",
        }
    }
}

/// The heading a parameter is listed under: one of Revit's groups, or one of the project's own, as typed. Written as the
/// group's name (`identity-data`) or the heading's words, so a file of 19 reads as it did.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Under {
    Group(Group),
    Own(String),
}

impl Under {
    /// What `text` names: a group by its name or its English heading, in any case, else a heading of the project's own;
    /// none for blank text.
    pub fn read(text: &str) -> Option<Under> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        let group = Group::ALL.into_iter().find(|g| g.key().eq_ignore_ascii_case(t) || g.label().eq_ignore_ascii_case(t));
        Some(group.map_or_else(|| Under::Own(t.to_string()), Under::Group))
    }

    /// Its heading, in English for one of Revit's groups (an interface translates it), as typed for one of the project's.
    pub fn label(&self) -> &str {
        match self {
            Under::Group(g) => g.label(),
            Under::Own(s) => s,
        }
    }

    /// The headings `unders` name, as a palette lists them: Revit's groups in their order, then the project's own by name.
    pub fn listed(unders: impl IntoIterator<Item = Under>) -> Vec<Under> {
        let mut all: Vec<Under> = unders.into_iter().collect();
        all.sort_by_key(|u| match u {
            Under::Group(g) => (Group::ALL.iter().position(|x| x == g).unwrap_or(0), String::new()),
            Under::Own(s) => (Group::ALL.len(), s.to_lowercase()),
        });
        all.dedup();
        all
    }

    /// Whether it is fit to keep: an own heading of one line, up to [`MAX_TEXT`] characters.
    pub fn check(&self, who: &str) -> Result<(), String> {
        match self {
            Under::Own(s) if s.chars().count() > MAX_TEXT || s.contains(['\n', '\r']) => {
                Err(format!("{who}: a heading of its own is one line, up to {MAX_TEXT} characters"))
            }
            _ => Ok(()),
        }
    }
}

impl Serialize for Under {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Under::Group(g) => s.serialize_str(g.key()),
            Under::Own(h) => s.serialize_str(h),
        }
    }
}

impl<'de> Deserialize<'de> for Under {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Under, D::Error> {
        let text = String::deserialize(d)?;
        Under::read(&text).ok_or_else(|| serde::de::Error::custom("a heading is a group's name or words of its own, not blank"))
    }
}

/// The longest URL a parameter holds, in characters.
pub const MAX_URL: usize = 2048;

/// A parameter: a type's (each type its own value) or, `instance`, each component's. A family parameter is the family's
/// own; with `shared`, it is a shared parameter, the same one in every family and project that holds that GUID.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub instance: bool,
    /// Where no type or component sets it: a number (yes/no, true or false), or a material's name.
    #[serde(default)]
    pub value: Value,
    /// Computed from the others, as Revit's formulas are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The heading it is listed under; none, its kind's ([`Parameter::group`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Under>,
    /// A shared parameter's GUID, which is the same wherever it is used: none, a family parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<crate::ids::Guid>,
    /// Reads a dimension and never drives one: a length or an angle that no type or component sets. Until labelled
    /// dimensions exist it holds its `value`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reporting: bool,
    /// A family type parameter's: the category of the families whose types it picks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Category>,
}

impl Parameter {
    /// The heading it is listed under: its own, else its kind's (lengths, areas, volumes and angles under Dimensions,
    /// materials under Materials and Finishes, powers and airflows under Mechanical, the rest under Other).
    pub fn group(&self) -> Under {
        self.group.clone().unwrap_or(Under::Group(match self.kind {
            Kind::Length | Kind::Area | Kind::Volume | Kind::Angle => Group::Dimensions,
            Kind::Material => Group::MaterialsAndFinishes,
            Kind::Power | Kind::Airflow => Group::Mechanical,
            _ => Group::Other,
        }))
    }

    /// The formula that works it out, when one does: then no type or component sets it, and Family Types and Properties
    /// show what it comes to, greyed, as Revit's do.
    pub fn driven(&self) -> Option<&str> {
        self.formula.as_deref()
    }

    /// What it may be on its own, `who` saying which it is: a family type parameter names its category, nothing else names one; a reporting parameter is a length or an angle worked out by no formula; a shared one's GUID
    /// is a GUID.
    pub fn check_own(&self, who: &str) -> Result<(), String> {
        match (self.kind, self.of) {
            (Kind::FamilyType, None) => {
                return Err(format!("{who}: a family type parameter needs `of`, the category of the families whose types it picks"));
            }
            (k, Some(_)) if k != Kind::FamilyType => return Err(format!("{who}: `of` is for a family type parameter; leave it out")),
            _ => {}
        }
        if self.reporting {
            if !matches!(self.kind, Kind::Length | Kind::Angle) {
                return Err(format!("{who}: a reporting parameter reads a dimension, so it is a length or an angle"));
            }
            if self.formula.is_some() {
                return Err(format!("{who}: a reporting parameter takes no formula: its dimension says what it is"));
            }
        }
        if let Some(u) = &self.group {
            u.check(who)?;
        }
        if let Some(g) = self.shared
            && g.pending().is_some()
        {
            return Err(format!("{who}: `shared` is a GUID, xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx, not {g}"));
        }
        Ok(())
    }
}

/// A number, or a formula over the family's parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Expr {
    Number(f64),
    Formula(String),
}

impl Default for Expr {
    fn default() -> Expr {
        Expr::Number(0.0)
    }
}

/// The shorthand a form (and a file of 17 or before) names its sketch plane by, from before reference planes: across the
/// family's x and y, swept up (Ref. Level); upright, across x and z, swept along +y (Center (Front/Back), whose normal is
/// -y, so its `from` and `to` are negated and swap places, a formula wrapped as `-(…)`; a revolve's angles stay as they
/// are); or across y and z, swept along x (Center (Left/Right)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Plane {
    #[default]
    Xy,
    Xz,
    Yz,
}

impl Plane {
    /// The datum it stands for.
    pub fn host(self) -> PlaneRef {
        PlaneRef::Plane(match self {
            Plane::Xy => REF_LEVEL,
            Plane::Xz => CENTER_FRONT_BACK,
            Plane::Yz => CENTER_LEFT_RIGHT,
        })
    }
}

impl Expr {
    /// Its negative: a number's, or the formula wrapped as `-(…)`.
    pub fn negated(&self) -> Expr {
        match self {
            Expr::Number(x) if *x == 0.0 => Expr::Number(0.0),
            Expr::Number(x) => Expr::Number(-x),
            Expr::Formula(f) => Expr::Formula(format!("-({f})")),
        }
    }
}

/// A round profile.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circle {
    pub centre: [Expr; 2],
    pub radius: Expr,
}

/// A round line: its middle, its radius, and the angles it runs between, degrees counter-clockwise from +x.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curve {
    pub centre: [Expr; 2],
    pub radius: Expr,
    #[serde(default)]
    pub from: Expr,
    pub to: Expr,
}

/// Which side of its point a label's lettering starts, is centred or ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    fn is_left(&self) -> bool {
        *self == Align::Left
    }
}

/// Where a label's point sits in its lettering: above it, in its middle, or below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// A Filled Region or a Masking Region of a family: the project's filled region in the family's axes. Its `sketch` is lines
/// drawn as a project region's sketch is (lines, arcs, circles and curves, each a part with an id and a GUID), whose numbers may be
/// formulas of the family's parameters (a tag's box as wide as its `Width`); read for a type, they are the project's sketch
/// lines, closed into an outline with its holes, an island in a hole an outline again, by the project's [`crate::sketch::solve`],
/// and drawn as a drafting filled region is ([`Fill::shape`]). The filled region type supplies its patterns, colours and
/// masking, as it does for project regions; an older component symbol may carry a single pattern instead and use the symbol's
/// colour. Its symbol's `style` is the line style its boundary is drawn in; none, Invisible lines, as it always was.
///
/// In a file and a command it is `{sketch: [line, …], type?, pattern?}`, each line as a form's sketch holds it
/// ([`sketch::FormLine`]). A file from before sketches holds `rings`, closed rings of points: each read as the straight lines
/// round it ([`sketch::profile_lines`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "FillIn")]
pub struct Fill {
    pub sketch: Vec<sketch::FormLine>,
    /// The filled region type. An annotation without an explicit type uses Solid Black.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "type")]
    pub type_name: Option<String>,
    /// The legacy single fill pattern of an untyped component symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

/// A fill as a file or a command gives it: its sketch, or the rings of a file from before sketches.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FillIn {
    #[serde(default)]
    sketch: Option<Vec<sketch::FormLine>>,
    #[serde(default)]
    rings: Option<Vec<Vec<[Expr; 2]>>>,
    #[serde(default, rename = "type")]
    type_name: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
}

impl TryFrom<FillIn> for Fill {
    type Error = String;
    fn try_from(f: FillIn) -> Result<Fill, String> {
        let sketch = match (f.sketch, f.rings) {
            (Some(lines), None) => lines,
            (None, Some(rings)) => rings.iter().flat_map(|r| sketch::profile_lines(r)).collect(),
            (None, None) => return Err("a fill takes its `sketch`: the lines round it".into()),
            (Some(_), Some(_)) => return Err("a fill takes its `sketch`, or the `rings` of a file from before sketches, not both".into()),
        };
        Ok(Fill { sketch, type_name: f.type_name, pattern: f.pattern })
    }
}

/// A fill read for a type ([`Fill::shape`]): its sketch lines, the project's, and the regions they close into, each outline
/// counter-clockwise with its holes, an arc as its chords, as a drafting filled region's sketch closes ([`crate::sketch::solve`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FillShape {
    pub lines: Vec<crate::sketch::SketchLine>,
    pub regions: Vec<crate::geom::Region>,
}

impl FillShape {
    /// The same shape with every point taken through `f`, a move, a turn, a mirror or a scale.
    pub fn map(&self, f: impl Fn(P2) -> P2) -> FillShape {
        let ring = |r: &Vec<P2>| r.iter().map(|p| f(*p)).collect::<Vec<P2>>();
        FillShape {
            lines: self.lines.iter().map(|l| crate::sketch::SketchLine { curve: l.curve.map_scaled(&f), ..l.clone() }).collect(),
            regions: self
                .regions
                .iter()
                .map(|r| crate::geom::Region { outer: ring(&r.outer), holes: r.holes.iter().map(ring).collect() })
                .collect(),
        }
    }

    /// Its regions' rings, outlines and holes, each once.
    pub fn rings(&self) -> impl Iterator<Item = &Vec<P2>> {
        self.regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
    }
}

impl Fill {
    /// Its lines' numbers and formulas.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.sketch.iter().flat_map(sketch::FormLine::exprs)
    }

    pub fn exprs_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        self.sketch.iter_mut().flat_map(sketch::FormLine::exprs_mut)
    }

    /// Its lines read by `num`, as the project's sketch lines; refused where a number can't be read.
    pub fn lines<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Vec<crate::sketch::SketchLine>, String> {
        self.sketch.iter().map(|l| l.curve(num)).collect()
    }

    /// Its lines read by `num` and closed into regions by the project's [`crate::sketch::solve`], as a drafting filled
    /// region's are; refused, saying why (each line named as a project sketch's are, [`crate::sketch::namer`]), where they
    /// don't close, cross or overlap, or a number can't be read.
    pub fn shape<'a>(&'a self, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<FillShape, String> {
        if self.sketch.len() > sketch::MAX_SKETCH {
            return Err(format!("its fill's sketch has {} lines, more than {}", self.sketch.len(), sketch::MAX_SKETCH));
        }
        if self.sketch.iter().any(|l| l.axis) {
            return Err("its fill's sketch has an axis line: a region has none".into());
        }
        let lines = self.lines(num)?;
        let solved = crate::sketch::solve(&lines)
            .map_err(|problems| format!("its fill's sketch: {}", crate::sketch::say(&problems, &crate::sketch::namer(&lines))))?;
        Ok(FillShape { lines, regions: solved.regions })
    }
}

/// A label a symbol letters: capitals `height` mm tall, `at` the middle of the line of text vertically, where `{Parameter Name}` in `value` reads
/// that parameter of the family, started, centred or ended (`align`) at `at`; it is drawn upright and unmirrored whatever the component does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub at: [Expr; 2],
    pub height: Expr,
    pub value: String,
    #[serde(default, skip_serializing_if = "Align::is_left")]
    pub align: Align,
    /// The text type its lettering is drawn in: the family's own (`Family::text_types`), else the project's of that name;
    /// none, the family's stroke lettering at `height`, as before. With a type, the type's size is its height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    /// Where `at` sits in its lettering; the middle of the line unless it says.
    #[serde(default, skip_serializing_if = "VAlign::is_middle")]
    pub valign: VAlign,
    /// Its box's width, in the family's units, past which its text wraps; none, it never does and its box is as wide as its
    /// lettering. Its box stands on `at` as `align` and `valign` say: its left side, middle or right side on it, and its
    /// top, middle or bottom (`annotation::text_box`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<Expr>,
    /// Its box's height, in the family's units: what the Family Editor resizes, snaps to and aligns, the lettering placed in
    /// it by `valign`; none, as tall as its lettering. An annotation family's only; nothing is drawn of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_height: Option<Expr>,
    /// Its Rotation, degrees counter-clockwise about `at`, a number or a formula, as a note's; none, level. An annotation
    /// family's only: a component's labels are always drawn upright.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Expr>,
    /// The parameters it shows, as Revit's Edit Label lists them; none, it letters `value` as it is. With parts its `value`
    /// is theirs as `{Parameter}` text ([`Label::parts_value`]), which a build from before parts letters the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<LabelPart>,
}

/// One parameter a label shows: the family's parameter, words before and after its value, what the Family Editor shows when
/// it says nothing, and whether the next part starts a line of its own. A part whose parameter says nothing is left out,
/// its words too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelPart {
    pub parameter: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sample: String,
    #[serde(default, rename = "break", skip_serializing_if = "std::ops::Not::not")]
    pub line_break: bool,
    /// A tag type's: the project's text type the line this part starts is lettered in; none, the tag type's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
}

/// The most parts a label shows.
pub const MAX_LABEL_PARTS: usize = 32;

impl Label {
    /// Parts `parts` as one `{Parameter}` text: each its prefix, `{parameter}` and suffix, a line's end after one that breaks
    /// and nothing else between two: a space between them is one a suffix or a prefix says.
    pub fn parts_value(parts: &[LabelPart]) -> String {
        Self::parts_value_between(parts, "")
    }

    /// [`Label::parts_value`] with `between` put between two parts on a line: what an older build wrote, a space.
    fn parts_value_between(parts: &[LabelPart], between: &str) -> String {
        let mut out = String::new();
        for (k, p) in parts.iter().enumerate() {
            if k > 0 {
                out.push_str(if parts[k - 1].line_break { "\n" } else { between });
            }
            out.push_str(&format!("{}{{{}}}{}", p.prefix, p.parameter, p.suffix));
        }
        out
    }

    /// Its parts as it letters them now: one an older build wrote, which put a space between two parts on a line, has that
    /// space put at the end of the first one's suffix, so it letters as it did; and its `value` their `{Parameter}` text.
    /// Its `value` says which build wrote it, so a label read again is left as it is.
    pub fn settle(&mut self) {
        if self.parts.is_empty() {
            return;
        }
        let older = Self::parts_value_between(&self.parts, " ");
        if self.value == older && self.value != Self::parts_value(&self.parts) {
            let n = self.parts.len();
            for p in self.parts.iter_mut().take(n.saturating_sub(1)).filter(|p| !p.line_break) {
                p.suffix.push(' ');
            }
        }
        self.value = Self::parts_value(&self.parts);
    }

    /// The parts a `{Parameter}` text of an older family says, where parts say it the same ([`Label::parts_value`]): the
    /// words before the first its prefix, after the last its suffix, and between two the first's suffix up to the line's end
    /// between them, or up to and with the first space, the rest the next one's prefix. None for one that names no parameter
    /// or can't be said so.
    pub fn parts_of(value: &str) -> Option<Vec<LabelPart>> {
        let names = fields(value).ok()?;
        if names.is_empty() {
            return None;
        }
        // The words round each `{…}`: before the first, between each two, after the last.
        let mut words: Vec<&str> = Vec::new();
        let mut rest = value;
        for _ in &names {
            let open = rest.find('{')?;
            let close = rest[open..].find('}')? + open;
            words.push(&rest[..open]);
            rest = &rest[close + 1..];
        }
        words.push(rest);
        let mut parts: Vec<LabelPart> = names.iter().map(|n| LabelPart { parameter: n.to_string(), ..LabelPart::default() }).collect();
        if let (Some(first), Some(last)) = (words.first(), words.last()) {
            parts[0].prefix = first.to_string();
            parts[names.len() - 1].suffix = last.to_string();
        }
        for k in 1..names.len() {
            let between = words[k];
            // A line's end is between them; else the first's suffix takes the words up to and with the first space.
            let (suffix, prefix, line_break) = match (between.find('\n'), between.find(' ')) {
                (Some(n), _) => (&between[..n], &between[n + 1..], true),
                (None, Some(sp)) => (&between[..=sp], &between[sp + 1..], false),
                (None, None) => (between, "", false),
            };
            parts[k - 1].suffix = suffix.to_string();
            parts[k - 1].line_break = line_break;
            parts[k].prefix = prefix.to_string();
        }
        (Label::parts_value(&parts) == value && parts.iter().all(|p| part_words(p).is_ok())).then_some(parts)
    }
}

/// Why part `p`'s words can't be kept, if they can't: each on one line, without braces, up to [`MAX_TEXT`] characters.
fn part_words(p: &LabelPart) -> Result<(), String> {
    for (what, words) in [("prefix", &p.prefix), ("suffix", &p.suffix), ("sample", &p.sample)] {
        if words.chars().count() > MAX_TEXT || words.chars().any(char::is_control) {
            return Err(format!("its {what} is words of up to {MAX_TEXT} characters on one line"));
        }
        if words.contains(['{', '}']) {
            return Err(format!("its {what} `{words}` has a brace, which a label's words can't hold"));
        }
    }
    if p.text_type.is_some() {
        return Err("its `text_type` is a tag type's; a label has a text type of its own".into());
    }
    Ok(())
}

impl Family {
    /// Each label with parts given its `value` as their `{Parameter}` text ([`Label::parts_value`]), which a build from
    /// before parts letters the same: what the `family` command does to what it is given.
    pub fn settle_labels(&mut self) {
        self.symbols.iter_mut().filter_map(|y| y.text.as_mut()).for_each(Label::settle);
    }
}

/// What a label of no parameter says in the Family Editor.
pub const EMPTY_LABEL: &str = "<Label>";

/// What label `l` letters for `values`: its parts, each its prefix, value and suffix (one that says nothing left out), nothing
/// else between two on a line; or, with none, its `value` with each `{Parameter}` read (`placeholder`: a name the family
/// hasn't left in braces). With `samples` (the Family Editor's drawing) a part shows its sample, else its parameter's name,
/// and a label of nothing [`EMPTY_LABEL`].
pub(crate) fn label_text(
    l: &Label,
    values: &BTreeMap<String, Val>,
    parameters: &[Parameter],
    samples: bool,
    placeholder: bool,
) -> Result<String, String> {
    if l.parts.is_empty() {
        // A label of no parameter yet (the Label tool's, while Edit Label is open) says so in the Family Editor, where it is
        // seen and picked.
        if samples && l.value.trim().is_empty() {
            return Ok(EMPTY_LABEL.to_string());
        }
        return if placeholder { said_text_or_placeholder(&l.value, values, parameters) } else { said_text(&l.value, values, parameters) };
    }
    let mut out = String::new();
    let mut broke = None;
    for p in &l.parts {
        // In the Family Editor, as Revit's, a part shows its Sample Value, else its parameter's name; in a project, its value.
        let said = if samples {
            if p.sample.trim().is_empty() { p.parameter.clone() } else { p.sample.clone() }
        } else {
            said_text_in(&format!("{{{}}}", p.parameter), values, parameters, false, placeholder)?
        };
        if said.trim().is_empty() {
            continue;
        }
        if broke == Some(true) {
            out.push('\n');
        }
        out.push_str(&format!("{}{said}{}", p.prefix, p.suffix));
        broke = Some(p.line_break);
        if out.chars().count() > MAX_TEXT {
            return Err(format!("its text is longer than {MAX_TEXT} characters"));
        }
    }
    Ok(out)
}

impl VAlign {
    fn is_middle(&self) -> bool {
        *self == VAlign::Middle
    }
}

/// A mark a family's plan draws in its own axes, sized by its parameters: the polyline of a `line` or an `arc`, a solid
/// disc, a label: its anchor, which is placed with the component, and its lettering, which never is (it is drawn upright,
/// by [`lettering`], wherever it ends up); or a component's fill: its sketch lines and the regions they close into, as a
/// drafting filled region's ([`Fill::shape`]), its filled region type or the fill pattern it names (none, solid), the line
/// style its boundary is drawn in (none, invisible), and where the pattern starts and which way its x runs (the family's
/// origin and x axis, placed with the component, so the pattern turns with it).
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A line through `pts`, in the project's line style `style`; none, its category's lines.
    Line {
        pts: Vec<P2>,
        style: Option<String>,
    },
    Dot {
        centre: P2,
        radius: f64,
    },
    Label {
        at: P2,
        height: f64,
        text: String,
        align: Align,
    },
    Fill {
        shape: FillShape,
        type_name: Option<String>,
        pattern: Option<String>,
        style: Option<String>,
        origin: P2,
        x: P2,
    },
}

/// What a family's plan snaps to of a symbol ([`Family::snap_shapes`]): a curve, by its ends, middles, centre and
/// quadrants and along it; or a point an annotation is placed by, which the Snaps dialog's annotation switch turns off.
#[derive(Clone, Debug, PartialEq)]
pub enum SnapShape {
    Curve(crate::curves::Curve),
    Anchor(P2),
}

impl SnapShape {
    /// The same shape moved without turning it over (a rigid motion: an array's step): its points through `f`.
    pub fn moved(&self, f: impl Fn(P2) -> P2) -> SnapShape {
        use crate::curves::Curve;
        match self {
            SnapShape::Anchor(p) => SnapShape::Anchor(f(*p)),
            SnapShape::Curve(Curve::Poly { points, arcs, closed }) => {
                SnapShape::Curve(Curve::Poly { points: points.iter().map(|p| f(*p)).collect(), arcs: arcs.clone(), closed: *closed })
            }
            SnapShape::Curve(Curve::Circle { centre, radius }) => SnapShape::Curve(Curve::Circle { centre: f(*centre), radius: *radius }),
            SnapShape::Curve(c) => SnapShape::Curve(c.map(f)),
        }
    }
}

/// A mark, the subcategory key it is drawn in (`dooropening`; none, its family's category) and the colour its symbol gives
/// it (none, the element's).
pub type Tagged = (Mark, Option<&'static str>, Option<[u8; 3]>);

impl Mark {
    /// The same mark with every point taken through `f`.
    pub fn map(&self, f: impl Fn(P2) -> P2) -> Mark {
        match self {
            Mark::Line { pts, style } => Mark::Line { pts: pts.iter().map(|p| f(*p)).collect(), style: style.clone() },
            Mark::Dot { centre, radius } => Mark::Dot { centre: f(*centre), radius: *radius },
            Mark::Label { at, height, text, align } => Mark::Label { at: f(*at), height: *height, text: text.clone(), align: *align },
            Mark::Fill { shape, type_name, pattern, style, origin, x } => Mark::Fill {
                shape: shape.map(&f),
                type_name: type_name.clone(),
                pattern: pattern.clone(),
                style: style.clone(),
                origin: f(*origin),
                x: f(*x),
            },
        }
    }

    /// The polyline of a `line` or an `arc`, in a line style or not.
    pub fn polyline(&self) -> Option<&[P2]> {
        match self {
            Mark::Line { pts, .. } => Some(pts),
            _ => None,
        }
    }

    /// The points it is drawn through or from: a line's, a dot's centre, a label's anchor, a fill's rings'.
    pub fn points(&self) -> Vec<P2> {
        match self {
            Mark::Line { pts, .. } => pts.clone(),
            Mark::Dot { centre, .. } => vec![*centre],
            Mark::Label { at, .. } => vec![*at],
            Mark::Fill { shape, .. } => shape.rings().flatten().copied().collect(),
        }
    }
}

/// A mark a family's plan draws in its own axes, and no view shows otherwise (a door's swing, a socket's circle): a `line`
/// through points, an `arc`, a `curve` (an ellipse or a spline), a `text` label, a `dot`, a solid disc, or a `fill`, a filled
/// area; a line, an arc or a curve on an upright `host` is what its elevations and sections draw instead
/// (`family/elevation.rs`); `visible` (a yes/no parameter, or a formula) whether it's there; `color` the colour it is drawn in (none, the element's: its category's, or what the view
/// gives it), which a view's override of the element, its category or its subcategory that sets a colour overrides in turn.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Symbol {
    /// Its id and GUID, as an element's: given when it's made, kept while it stays where it is in its list.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    /// Pin keeps this part in place. Copies start unpinned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line: Vec<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<Curve>,
    /// An ellipse or a spline ([`linework`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<Box<linework::SymbolCurve>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Label>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dot: Option<Circle>,
    /// A filled area; none for a line, an arc, a curve, a text or a dot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    /// The revisions of the sheet a title block is on, in a table; none for any other symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revisions: Option<revision_table::RevisionTable>,
    /// A flip arrow, which turns its instances over: no plan draws it, and a front end shows it on the one selected
    /// ([`crate::flips`]). It reads `visible` alone of the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<crate::flips::FlipArrow>,
    /// The project's line style its line, arc or curve is drawn in; none, `Thin Lines`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// The subcategory of its family's category it is drawn in, by its English name (`Opening`: a door's swing, a window's
    /// opening lines), which a view hides and restyles apart from the rest ([`crate::graphics::SUBCATEGORIES`]); none, the
    /// category itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<String>,
    /// Its Visibility Settings (F8): the detail levels it is drawn at; none, Medium and Fine
    /// ([`visibility::SYMBOL_DEFAULT`]), as a plan's symbols always were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// What its line or arc is drawn on, in that plane's own axes as a form's profile is: Ref. Level, the plan's, or an upright
    /// plane, which elevations and sections that look at it draw it on (a window's opening lines).
    #[serde(default, skip_serializing_if = "PlaneRef::is_ref_level")]
    pub host: PlaneRef,
    /// Which side of its upright plane it is seen from.
    #[serde(default, skip_serializing_if = "elevation::SeenFrom::is_both")]
    pub seen_from: elevation::SeenFrom,
}

/// What a connector joins: `power` carries a load, `switch` only switches one, `pipe` joins a pipe of its `domain`, `duct`
/// a duct, `tray` a cable tray, `conduit` a conduit, `data` a data cable and `earthing` an earthing conductor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorKind {
    #[default]
    Power,
    Switch,
    Pipe,
    Data,
    Earthing,
    Duct,
    Tray,
    Conduit,
}

impl ConnectorKind {
    /// Whether it is an electrical device's, which has a `system` and draws (or switches) a load.
    pub fn electrical(self) -> bool {
        matches!(self, ConnectorKind::Power | ConnectorKind::Switch)
    }

    /// Whether it joins a run (a pipe, a duct, a cable tray or a conduit), so it faces a way and has a section.
    pub fn routed(self) -> bool {
        matches!(self, ConnectorKind::Pipe | ConnectorKind::Duct | ConnectorKind::Tray | ConnectorKind::Conduit)
    }

    /// The carrier whose run it joins: a pipe's, a duct's, a tray's or a conduit's; none for the others.
    pub fn carrier(self) -> Option<crate::routing::Carrier> {
        use crate::routing::Carrier;
        match self {
            ConnectorKind::Pipe => Some(Carrier::Pipe),
            ConnectorKind::Duct => Some(Carrier::Duct),
            ConnectorKind::Tray => Some(Carrier::CableTray),
            ConnectorKind::Conduit => Some(Carrier::Conduit),
            _ => None,
        }
    }

    /// Its connector's word, as a file spells it.
    pub fn word(self) -> &'static str {
        match self {
            ConnectorKind::Power => "power",
            ConnectorKind::Switch => "switch",
            ConnectorKind::Pipe => "pipe",
            ConnectorKind::Data => "data",
            ConnectorKind::Earthing => "earthing",
            ConnectorKind::Duct => "duct",
            ConnectorKind::Tray => "tray",
            ConnectorKind::Conduit => "conduit",
        }
    }
}

/// What a pipe's, a duct's, a tray's or a conduit's connector carries. A pipe's: cold or hot water, hot water's
/// recirculation, waste (sewage), vent, storm water, gas, irrigation or fire water, the water that heats or cools (hydronic)
/// on its way out and back, or refrigerant; a duct's: supply, return, exhaust or
/// outside air; a tray's or a conduit's: power, data or control cables. Any of them may be `other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Cold,
    Hot,
    Waste,
    Vent,
    Storm,
    Gas,
    Irrigation,
    Fire,
    Recirculation,
    HydronicSupply,
    HydronicReturn,
    Refrigerant,
    SupplyAir,
    ReturnAir,
    ExhaustAir,
    OutsideAir,
    Power,
    Data,
    Control,
    Other,
}

impl Domain {
    /// The domains a connector of `kind` may carry, in the order they are offered; none for a kind that carries no domain.
    pub fn of(kind: ConnectorKind) -> &'static [Domain] {
        use Domain::*;
        match kind {
            ConnectorKind::Pipe => {
                &[Cold, Hot, Waste, Vent, Storm, Gas, Irrigation, Fire, Recirculation, HydronicSupply, HydronicReturn, Refrigerant, Other]
            }
            ConnectorKind::Duct => &[SupplyAir, ReturnAir, ExhaustAir, OutsideAir, Other],
            ConnectorKind::Tray | ConnectorKind::Conduit => &[Power, Data, Control, Other],
            _ => &[],
        }
    }

    /// Its word, as a file spells it.
    pub fn word(self) -> &'static str {
        use Domain::*;
        match self {
            Cold => "cold",
            Hot => "hot",
            Waste => "waste",
            Vent => "vent",
            Storm => "storm",
            Gas => "gas",
            Irrigation => "irrigation",
            Fire => "fire",
            Recirculation => "recirculation",
            HydronicSupply => "hydronic_supply",
            HydronicReturn => "hydronic_return",
            Refrigerant => "refrigerant",
            SupplyAir => "supply_air",
            ReturnAir => "return_air",
            ExhaustAir => "exhaust_air",
            OutsideAir => "outside_air",
            Power => "power",
            Data => "data",
            Control => "control",
            Other => "other",
        }
    }
}

/// A duct's or a cable tray's connector's section: round (sized by `size`, its diameter), rectangular or oval (sized by
/// `width` and `depth`). A pipe's and a conduit's are round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorShape {
    #[default]
    Round,
    Rect,
    Oval,
}

/// Which way what it carries goes through it: into the family (`in`, as water into a basin), out of it (`out`, as waste
/// from a WC) or either way (`both`, the default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flow {
    In,
    Out,
    #[default]
    Both,
}

impl Flow {
    fn is_both(&self) -> bool {
        *self == Flow::Both
    }
}

/// The largest connector size, mm.
pub const MAX_CONNECTOR_SIZE: f64 = 2000.0;

/// How a connector's load is shared among its poles: the same on each (`power-balanced`), or each its own
/// (`power-unbalanced`); a `switch` has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorSystem {
    #[default]
    PowerBalanced,
    PowerUnbalanced,
    Switch,
}

/// A connector's load in volt-amperes: one number (shared evenly among the poles), or, for an unbalanced connector,
/// one for each pole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Load {
    One(Expr),
    PerPhase(Vec<Expr>),
}

impl Default for Load {
    fn default() -> Load {
        Load::One(Expr::default())
    }
}

/// Where a family joins a system, as Revit's connector does: what an electrical device draws, what a switch controls, where
/// a pipe or a cable meets it. `voltage`, `load_va` and `power_factor` are numbers or formulas over the family's parameters,
/// so a type or a component can set them, and so are its place (`at`, in the family's axes: x along it, y to its left, z up
/// from its base), the way it faces (`direction`, out of the family: the way a pipe leaves it) and its `size`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connector {
    /// Its id and GUID, as an element's: given when it's made, kept while it stays where it is in its list.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    /// Pin keeps this part in place. Copies start unpinned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// What it's called in its family (`Waste`, `Cold water`), for people; none is fine.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub kind: ConnectorKind,
    /// How a `power` connector shares its load, or `switch`; the other kinds have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<ConnectorSystem>,
    /// What a `pipe`, `duct`, `tray` or `conduit` connector carries ([`Domain::of`]); none on a fitting or an accessory,
    /// which takes its run's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<Domain>,
    #[serde(default, skip_serializing_if = "Flow::is_both")]
    pub flow: Flow,
    /// Where it is, mm, in the family's axes. A `pipe`, `data` or `earthing` connector has one; an electrical device's may.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[Expr; 3]>,
    /// The way it faces, out of the family, in its axes: any length but none. A `pipe` connector has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[Expr; 3]>,
    /// Its size, mm: a pipe's or a conduit's connector's nominal diameter, which it has, and a round duct's or tray's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Expr>,
    /// A duct's or a tray's connector's section: round (the default) has a `size`, rectangular and oval a `width` and a
    /// `depth`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<ConnectorShape>,
    /// A rectangular or an oval connector's width and depth, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<Expr>,
    #[serde(default = "one_pole")]
    pub poles: u8,
    /// Volts.
    #[serde(default)]
    pub voltage: Expr,
    #[serde(default)]
    pub load_va: Load,
    #[serde(default = "unity")]
    pub power_factor: Expr,
    /// What the device is for: `lighting`, `receptacle`…, as a schedule would group it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub classification: String,
}

fn one_pole() -> u8 {
    1
}

fn unity() -> Expr {
    Expr::Number(1.0)
}

/// A component's connector, worked out, with its place and the way it faces in the model (none for one without a place).
pub type PlacedConnector = (ConnectorValues, Option<[f64; 3]>, Option<[f64; 3]>);

/// A connector, worked out for one type and one component's values.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectorValues {
    pub id: crate::ids::Id,
    pub guid: crate::ids::Guid,
    pub name: String,
    pub kind: ConnectorKind,
    pub system: Option<ConnectorSystem>,
    pub domain: Option<Domain>,
    pub flow: Flow,
    /// In the family's axes, mm.
    pub at: Option<[f64; 3]>,
    /// A unit vector, in the family's axes.
    pub direction: Option<[f64; 3]>,
    /// mm: a round connector's diameter.
    pub size: Option<f64>,
    pub shape: ConnectorShape,
    /// mm: a rectangular or an oval connector's.
    pub width: Option<f64>,
    pub depth: Option<f64>,
    pub poles: u8,
    pub voltage: f64,
    /// The whole load, VA: the phases' sum.
    pub load_va: f64,
    /// Each phase's load, VA; none for a switch.
    pub load_va_by_phase: Vec<f64>,
    pub power_factor: f64,
    pub classification: String,
}

/// A solid of a family, in its own axes (x along the component's angle, y to its left, z up from
/// its base): a profile drawn on `host` and swept along its normal from `from` to `to`; or, with an
/// `axis`, turned about it from `from` to `to` degrees; or triangles, as a file brings them. A
/// material's name, or a material parameter's, says what it's made of; `visible` (a yes/no
/// parameter, or a formula) whether it's there. A `void` is no solid: it cuts the solid forms listed
/// before it that it passes through, and is never seen itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, try_from = "FormIn")]
pub struct Form {
    /// Its id and GUID, as an element's: given when it's made, kept while it stays where it is in its list.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    /// Pin keeps this part in place. Copies start unpinned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The plane its profile is drawn on, in that plane's axes, and swept along its normal from `from` to `to`
    /// (Revit's Extrusion Start and End); a revolve turns in it. Ref. Level unless said.
    #[serde(default)]
    pub host: PlaneRef,
    /// Its profile's lines and arcs, and a revolve's axis line ([`sketch`]): in place of a file of 17's `profile`,
    /// `circle` and `axis`, which are read as such lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<sketch::FormLine>,
    /// Its start and end along its plane's normal; a revolve's, the angles it turns from and to, right-handed from its
    /// axis' first point toward its second, a full turn at most.
    #[serde(default)]
    pub from: Expr,
    #[serde(default)]
    pub to: Expr,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub void: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<Expr>,
    /// Shared, so an undo step's copy of the model doesn't copy it.
    #[serde(default, skip_serializing_if = "no_mesh")]
    pub mesh: Arc<Vec<[P3; 3]>>,
    /// Model by Code ([`code`]): a script that makes its shape from the family's parameters, in the family's own axes, in place
    /// of a sketch or a mesh. Its solids (each its own material, else this form's), or its one or two surfaces.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// A Blend's top (F6): lines in its host plane's axes, at `to` along its normal; its `sketch` is then its base, at `from`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top: Vec<sketch::FormLine>,
    /// A Sweep's profile, or a Swept Blend's two (F6): its `sketch` is then the path they are swept along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sweep: Option<forms::Swept>,
    /// Edit Vertices' Twist (F6): a Blend's top's, or a Swept Blend's second profile's, first vertex moved on by so many.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub twist: i32,
    /// Its Visibility Settings (F8): the views it is drawn in by the way they look and their detail level. None draws as a
    /// file of 17 did. A void cuts whatever they say: they are drawing, and a void is never drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// What a void cuts (F10d): none, [`Cuts::Both`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuts: Option<Cuts>,
    /// The subcategory of its family's category it is drawn in, as a symbol's ([`Symbol::subcategory`]): one of its
    /// category's built-in ones or of the family's own, by name in any case. Its lines take that subcategory's object style
    /// and a view's row of it, and a view that hides it leaves this form out. None, the category itself; a void has none,
    /// as it is never drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<String>,
    /// Additional cutters by GUID: a solid form, or a form-cutting void listed before this solid ([`cutting`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_by: Vec<crate::ids::Guid>,
    /// Form-cutting voids listed after this solid that are exempt from cutting it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncut_by: Vec<crate::ids::Guid>,
    /// Solid forms joined to this one. Each cuts this form at the overlap.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined_by: Vec<crate::ids::Guid>,
    /// In a scratch view, retain the original solid for Cut and Join while drawing it in another component.
    #[serde(skip)]
    pub cutting_only: bool,
    /// Materials laid over some of its faces, each named by its face key ([`FormFace`]), one entry a face. Paint is
    /// surface only: the 3D view and glTF show it, and plans, sections and elevations draw a painted face's surface pattern
    /// in projection, while cut patterns, IFC and schedules keep `material`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paint: Vec<FormPaint>,
}

/// One face of a form painted: its key, and a material of the library or a material parameter of the family, as
/// a form's own `material` is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormPaint {
    pub face: FormFace,
    pub material: String,
}

/// How many faces of one form may be painted.
pub const MAX_PAINT: usize = 1000;

/// What a void cuts (F10d): the solid forms listed before it that it reaches, and in a door's or a window's family the wall
/// it stands in where it reaches into it, whatever its place in the list (`both`, a void's unless said); the wall alone
/// (`host`: an opening's void round the frame, which it would otherwise cut away); or the forms alone (`forms`: a sash's
/// light, which cuts the sash and leaves the wall its rectangle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cuts {
    #[default]
    Both,
    Host,
    Forms,
}

impl Cuts {
    /// Whether it cuts the solid forms listed before it.
    pub fn forms(self) -> bool {
        self != Cuts::Host
    }

    /// Whether it cuts the host.
    pub fn host(self) -> bool {
        self != Cuts::Forms
    }
}

impl Form {
    /// What it cuts, a void: as it says, else both.
    pub fn cuts(&self) -> Cuts {
        self.cuts.unwrap_or_default()
    }
}

fn is_zero_i32(x: &i32) -> bool {
    *x == 0
}

fn no_mesh(mesh: &Arc<Vec<[P3; 3]>>) -> bool {
    mesh.is_empty()
}

/// A form as a command or a file gives it: `host`, or `plane`, the shorthand from before reference planes ([`Plane`]).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FormIn {
    #[serde(default)]
    id: crate::ids::Id,
    #[serde(default)]
    guid: crate::ids::Guid,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    host: Option<PlaneRef>,
    #[serde(default)]
    plane: Option<Plane>,
    #[serde(default)]
    sketch: Vec<sketch::FormLine>,
    #[serde(default)]
    profile: Vec<[Expr; 2]>,
    #[serde(default)]
    circle: Option<Circle>,
    #[serde(default)]
    from: Expr,
    #[serde(default)]
    to: Expr,
    #[serde(default)]
    axis: Option<[[Expr; 2]; 2]>,
    #[serde(default)]
    void: bool,
    #[serde(default)]
    material: String,
    #[serde(default)]
    visible: Option<Expr>,
    #[serde(default)]
    mesh: Arc<Vec<[P3; 3]>>,
    #[serde(default)]
    code: String,
    #[serde(default)]
    top: Vec<sketch::FormLine>,
    #[serde(default)]
    sweep: Option<forms::Swept>,
    #[serde(default)]
    twist: i32,
    #[serde(default)]
    visibility: Option<Visibility>,
    #[serde(default)]
    cuts: Option<Cuts>,
    #[serde(default)]
    subcategory: Option<String>,
    #[serde(default)]
    cut_by: Vec<crate::ids::Guid>,
    #[serde(default)]
    uncut_by: Vec<crate::ids::Guid>,
    #[serde(default)]
    joined_by: Vec<crate::ids::Guid>,
    #[serde(default)]
    paint: Vec<FormPaint>,
}

impl TryFrom<FormIn> for Form {
    type Error = String;
    fn try_from(f: FormIn) -> Result<Form, String> {
        let (host, from, to) = match (f.host, f.plane) {
            (Some(_), Some(_)) => return Err("a form takes `host` or `plane` (the shorthand for a datum), not both".into()),
            (Some(host), None) => (host, f.from, f.to),
            (None, None) => (PlaneRef::default(), f.from, f.to),
            // Across x and z it swept along +y; Center (Front/Back)'s normal is -y.
            (None, Some(Plane::Xz)) if f.axis.is_none() && !f.sketch.iter().any(|l| l.axis) => {
                (Plane::Xz.host(), f.to.negated(), f.from.negated())
            }
            (None, Some(plane)) => (plane.host(), f.from, f.to),
        };
        // The shorthands from before sketches add to the sketch what it doesn't have: its profile, its axis.
        let mut lines = f.sketch;
        let profile = usize::from(!f.profile.is_empty()) + usize::from(f.circle.is_some());
        if profile > 1 || (profile == 1 && lines.iter().any(|l| !l.axis)) {
            return Err("a form's profile is its `sketch`, its `profile` or its `circle`, one of them".into());
        }
        if !f.profile.is_empty() {
            lines.splice(0..0, sketch::profile_lines(&f.profile));
        }
        if let Some(c) = &f.circle {
            lines.insert(0, sketch::circle_line(c));
        }
        if let Some(a) = &f.axis {
            if lines.iter().any(|l| l.axis) {
                return Err("a form's axis is its `axis` or its sketch's axis line, one of them".into());
            }
            lines.push(sketch::axis_line(a));
        }
        Ok(Form {
            id: f.id,
            guid: f.guid,
            pinned: f.pinned,
            host,
            sketch: lines,
            from,
            to,
            void: f.void,
            material: f.material,
            visible: f.visible,
            mesh: f.mesh,
            code: f.code,
            top: f.top,
            sweep: f.sweep,
            twist: f.twist,
            visibility: f.visibility,
            cuts: f.cuts,
            subcategory: f.subcategory,
            cut_by: f.cut_by,
            uncut_by: f.uncut_by,
            joined_by: f.joined_by,
            cutting_only: false,
            paint: f.paint,
        })
    }
}

/// A family: its parameters, its types (each its type parameters' values where they aren't the
/// parameters' own), its reference planes and lines, and its forms.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Family {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptive: Option<crate::adaptive::Definition>,
    #[serde(default)]
    pub category: Category,
    /// An annotation family's Scale with View: its millimetres are its paper's and grow with the view (on, the default), or
    /// the model's and stay as they are. Components never read it.
    #[serde(default = "options::yes", skip_serializing_if = "options::is_yes")]
    pub scale_with_view: bool,
    /// An annotation family's Text Upright: its labels stay horizontal when its instance is turned. Off, they turn with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_upright: bool,
    /// An annotation family's Text Rotates: its labels turn with the instance, but a half-turn is flipped back to read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_rotates: bool,
    /// A detail item's Line Based: placed by two points, as a detail line is, and its instance `Length` is the distance
    /// between them (`detail_component` `end`). Off, placed by one point and turned by an angle.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub line_based: bool,
    /// Which fixture or fitting of its category it is (`wc`, `bend`…), one of [`Category::kinds`]: IFC writes its
    /// components' predefined type from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The IFC class its components came in from a file as, which a generic family's go back out as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ifc: Option<IfcClass>,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    /// Pictures embedded in a standalone family. In a project, these are interned in its picture table.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "crate::texture::deserialize_images")]
    pub images: BTreeMap<String, crate::texture::Picture>,
    #[serde(default)]
    pub types: BTreeMap<String, BTreeMap<String, Value>>,
    /// A planting family's types' plants, by the type's name: the plant of the database each is, or the values typed
    /// for one that is in none ([`crate::plants::TypePlant`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plants: BTreeMap<String, crate::plants::TypePlant>,
    /// Its reference planes: its three datums first ([`datums`], pinned), then its own. A family read without the datums
    /// gets them.
    #[serde(default = "datums", deserialize_with = "planes::with_datums")]
    pub planes: Vec<RefPlane>,
    /// Its reference lines, each with four planes a form may be drawn on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<RefLine>,
    /// Its straight model lines, drawn on work planes in family coordinates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_lines: Vec<ModelLine>,
    #[serde(default)]
    pub forms: Vec<Form>,
    /// A profile family's cross-section ([`profile`]): lines and arcs in its own x and y, mm, numbers or formulas over its
    /// parameters, closing into loops around its origin. Only a family of [`Category::Profile`] has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<sketch::FormLine>,
    /// A truss family's webs ([`truss`]): where along a truss each one's foot and head are, numbers or formulas over its
    /// parameters. Only a family of [`Category::Truss`] has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub webs: Vec<truss::Web>,
    /// Its dimensions (F7): between its planes and its extrusions' ends, labelled, locked and EQ, and the locks Align leaves;
    /// what they hold is solved when a type is built (`constraints.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<FamilyDimension>,
    /// What its plan draws besides its forms: lines, arcs, labels and dots of its own, in any category.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Symbol>,
    /// The subcategories of its category it defines, each with the pens, colour and pattern it starts with in a project
    /// ([`crate::subcategory`]): its symbols may be drawn in them as in its category's built-in ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subcategories: Vec<crate::subcategory::FamilySubcategory>,
    /// Whether a door's or a window's family with no flip arrow of its own turns over both ways (on, the default) or, off,
    /// neither: its author took its arrows out ([`Family::flips`]).
    #[serde(default = "options::yes", skip_serializing_if = "options::is_yes")]
    pub flip_arrows: bool,
    /// How a door's or a window's leaves open, which IFC and schedules say; none, a door swings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<crate::model::Operation>,
    /// Where it joins a system: an electrical device's load, a switch. At most one is `power`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connectors: Vec<Connector>,
    /// Revit's Work Plane-Based: its components may be hosted on a reference plane (`Component::host`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub work_plane_based: bool,
    /// Revit's Always Vertical, on by default: a component hosted on a sloped plane stays upright, turning about z only;
    /// off, it tilts with the plane (`Model::component_placement`).
    #[serde(default = "options::yes", skip_serializing_if = "options::is_yes")]
    pub always_vertical: bool,
    /// Revit's Default Elevation, mm: the height over its level a component of a family that isn't work plane-based is
    /// placed at when it is given none.
    #[serde(default, skip_serializing_if = "options::is_zero")]
    pub default_elevation: f64,
    /// A project component of this family may cut a selected project element through Cut Geometry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut_with_voids_when_loaded: bool,
    /// Revit's Shared, for nested families: kept (not read yet).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    /// The point, in its own axes (mm, numbers or formulas over its length parameters), whose room a component is in; none,
    /// its insertion point's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_calculation_point: Option<[Expr; 3]>,
    /// A title block's drawing area, where its sheet's views go: its least and greatest corners in paper mm, numbers or
    /// formulas of its parameters (`Sheet Width`, `Sheet Height`), inside every type's paper (`title_block.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing_area: Option<[[Expr; 2]; 2]>,
    /// A title block's sheet prints its standard's folding marks (on, the default); off, none.
    #[serde(default = "options::yes", skip_serializing_if = "options::is_yes")]
    pub folding_marks: bool,
    /// Whether sections cut its forms, over its category's rule ([`Family::cuts_in_views`]); none, the category's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_in_views: Option<bool>,
    /// Its OmniClass number and title, which IFC writes as a classification reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omniclass: Option<OmniClass>,
    /// The families loaded into it (T6a), each its whole definition, carried inside it ([`nested`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nested: Vec<NestedFamily>,
    /// The instances of its nested families placed in it, built into its own pieces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nested_instances: Vec<NestedInstance>,
    /// The origin the instances placed of it were placed against, in its axes (O1, [`origin`]): its [`Family::origin`] but
    /// in a file of a build that placed every family by its datums, which leaves it out.
    #[serde(default, skip_serializing_if = "PlacedOrigin::datums")]
    pub placed_origin: PlacedOrigin,
    /// The 3D model it was made from (`import_mesh`), which Manage Links lists and `reload_mesh` reads again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::mesh_in::Source>,
    /// Its own text types, by name, as Revit's annotation families hold theirs: what its texts and labels are lettered in
    /// (`Label::text_type`). A name it hasn't is the project's ([`Family::text_type`]), as a family made before it had any
    /// names one. They stay the family's when it's loaded: the project's text types are never changed by them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub text_types: BTreeMap<String, crate::text::TextType>,
    /// Its own line styles, line patterns, fill patterns and filled region types, by name, as Revit's family carries them
    /// (`family/styles.rs`): what its symbols are drawn in. Loaded, those its symbols use come into the project where it has
    /// none of their name; where it has, the project's is used, and a warning says so where the family's differs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub line_styles: BTreeMap<String, crate::lines::LineStyle>,
    /// Both line styles and subcategories name patterns in this table. On load, the project keeps its own definition
    /// of an existing name and takes only the patterns used by the family.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub line_patterns: BTreeMap<String, crate::lines::LinePattern>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fill_patterns: BTreeMap<String, crate::fills::FillPattern>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub region_types: BTreeMap<String, crate::fills::FilledRegionType>,
    /// Its groups of symbols (Create Group) and the arrays that repeat a group (`family/groups.rs`): an array's items but
    /// the first are worked out wherever it is drawn, so its count may be a formula of its parameters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<groups::Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrays: Vec<groups::GroupArray>,
    /// Its labels' parts that say nothing show their samples (`LabelPart::sample`): the Family Editor's drawing of it, never a
    /// project's, and never kept in a file.
    #[serde(skip)]
    pub samples: bool,
    /// An array's 3D parts show where they are drawn too, though no item stands there (its count none, or its `fit` between): the
    /// Family Editor's drawing of it, never a project's, and never kept in a file.
    #[serde(skip)]
    pub show_drawn: bool,
    /// A fitting family's contract with the solver ([`crate::routing::contract`]): which carrier's fitting it is, which
    /// part, and the parameters its angle and its connectors' sizes are set by; none for any other family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<crate::routing::FittingRole>,
}

impl Default for Family {
    fn default() -> Family {
        Family {
            adaptive: None,
            category: Category::default(),
            scale_with_view: true,
            text_upright: false,
            text_rotates: false,
            line_based: false,
            kind: None,
            ifc: None,
            parameters: Vec::new(),
            images: BTreeMap::new(),
            types: BTreeMap::new(),
            plants: BTreeMap::new(),
            planes: datums(),
            lines: Vec::new(),
            model_lines: Vec::new(),
            forms: Vec::new(),
            profile: Vec::new(),
            webs: Vec::new(),
            dimensions: Vec::new(),
            symbols: Vec::new(),
            subcategories: Vec::new(),
            flip_arrows: true,
            operation: None,
            connectors: Vec::new(),
            work_plane_based: false,
            always_vertical: true,
            default_elevation: 0.0,
            cut_with_voids_when_loaded: false,
            shared: false,
            room_calculation_point: None,
            drawing_area: None,
            folding_marks: true,
            cut_in_views: None,
            omniclass: None,
            nested: Vec::new(),
            nested_instances: Vec::new(),
            placed_origin: PlacedOrigin::default(),
            source: None,
            text_types: BTreeMap::new(),
            line_styles: BTreeMap::new(),
            line_patterns: BTreeMap::new(),
            fill_patterns: BTreeMap::new(),
            region_types: BTreeMap::new(),
            groups: Vec::new(),
            arrays: Vec::new(),
            samples: false,
            show_drawn: false,
            routing: None,
        }
    }
}

/// The IFC class a product came in as, which a generic family remembers (BIMCraft has no element for it): the class as STEP
/// writes it (`IFCPLATE`), its predefined type (`CURTAIN_PANEL`), and the object type that says what it is where its predefined
/// type is `USERDEFINED` or its type object is named otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IfcClass {
    pub class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predefined: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_type: Option<String>,
}

/// The longest IFC class or predefined type a family remembers: IFC's longest are half of it.
pub const MAX_IFC_NAME: usize = 64;

impl IfcClass {
    /// As IFC writes it: the class and the predefined type in capitals, whatever case they were typed in.
    pub fn written(mut self) -> IfcClass {
        self.class = self.class.trim().to_ascii_uppercase();
        self.predefined = self.predefined.map(|p| p.trim().trim_matches('.').to_ascii_uppercase());
        self
    }

    /// Why it isn't one IFC can write, if it isn't: a class `IFC` and capitals or digits, a predefined type of capitals, digits
    /// and `_`, an object type of text.
    pub fn check(&self) -> Result<(), String> {
        let name = |what: &str, v: &str, ok: &dyn Fn(char) -> bool| {
            let shown: String = v.chars().take(40).collect();
            if v.is_empty() || v.len() > MAX_IFC_NAME || !v.chars().all(ok) {
                Err(format!("`ifc` `{what}` `{shown}`: IFC's names are capitals, digits and `_`, up to {MAX_IFC_NAME}"))
            } else {
                Ok(())
            }
        };
        name("class", &self.class, &|c| c.is_ascii_uppercase() || c.is_ascii_digit())?;
        if !self.class.starts_with("IFC") {
            return Err(format!("`ifc` `class` `{}`: an IFC class starts with `IFC` (`IFCPLATE`)", self.class));
        }
        if let Some(p) = &self.predefined {
            name("predefined", p, &|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')?;
        }
        if let Some(o) = &self.object_type
            && (o.trim().is_empty() || o.chars().count() > MAX_TEXT || o.chars().any(char::is_control))
        {
            return Err(format!("`ifc` `object_type`: text of 1 to {MAX_TEXT} characters on one line"));
        }
        Ok(())
    }
}

/// A parameter's value, worked out: a number (yes/no, 1 or 0), a material's name or words, or a family type parameter's
/// choice (T24): a family the family nests and one of its types, none where `family` is empty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Val {
    Number(f64),
    Text(String),
    Currency(Currency),
    Empty,
    Choice {
        family: String,
        #[serde(rename = "type")]
        type_name: String,
    },
}

/// An authored input to a bound-choice trial, after reading it as its parameter's kind.
/// A symbol can print the sign of zero, so the number's sign matters to validation.
#[derive(Eq, Hash, PartialEq)]
enum ChoiceTrialInput {
    Number(u64),
    Text(String),
    Currency(Currency),
    Empty,
    Choice(String, String),
}

impl From<Val> for ChoiceTrialInput {
    fn from(value: Val) -> Self {
        match value {
            Val::Number(n) => Self::Number(n.to_bits()),
            Val::Text(text) => Self::Text(text),
            Val::Currency(amount) => Self::Currency(amount),
            Val::Empty => Self::Empty,
            Val::Choice { family, type_name } => Self::Choice(family, type_name),
        }
    }
}

impl Val {
    /// The family and type a family type parameter's value picks; none where it is no choice, or picks none.
    pub fn chosen(&self) -> Option<(&str, &str)> {
        match self {
            Val::Choice { family, type_name } if !family.is_empty() => Some((family, type_name)),
            _ => None,
        }
    }

    /// No family type picked.
    pub fn no_choice() -> Val {
        Val::Choice { family: String::new(), type_name: String::new() }
    }
}

/// Category `c` as a file and a command name it: `generic`, `furniture`.
pub(crate) fn category_name(c: Category) -> String {
    serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// How a family type is said: `Family : Type`, or nothing for none.
pub fn said_choice(v: &Val) -> String {
    v.chosen().map(|(f, t)| format!("{f} : {t}")).unwrap_or_default()
}

/// A form's solid in the family's own axes: its triangles, its caps' first; its outline seen from
/// above, from its bottom to its top, what it's made of; a round one's sides read as one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub tris: Vec<[P3; 3]>,
    pub caps: usize,
    pub outline: Vec<P2>,
    /// The holes in its outline seen from above (F6: a sweep round a closed path on a level plane), each clockwise.
    pub holes: Vec<Vec<P2>>,
    pub bottom: f64,
    pub top: f64,
    pub material: String,
    pub round: bool,
    /// Its form's Visibility Settings (and a nested instance's over them): where views draw it. None, as a file of 17 drew it.
    pub vis: Option<Visibility>,
    /// The subcategory key its form is drawn in ([`Family::subcategory_key`]); none, its family's category.
    pub sub: Option<&'static str>,
    /// The shared nested instance it is part of (T6b), as the GUIDs of the nested instances from the family's down to it: an
    /// element of its own in a project ([`crate::nested_elements`]). Empty for the family's own forms and what a nested
    /// instance that isn't shared absorbs.
    pub nested: Vec<crate::ids::Guid>,
    /// Which face of its form each triangle is, as its place in `keys`, one per triangle; none, untagged. Worked out with
    /// the triangles and never kept in a file ([`faces`]).
    pub faces: Vec<u32>,
    /// The face keys `faces` index ([`FormFace`]), each once.
    pub keys: Vec<FormFace>,
    /// The material each of `keys` is painted, in step with it (an empty name, unpainted); empty, nothing is.
    pub paint: Vec<String>,
    /// The GUID of the form it is of (nil, of none: a door's generated equipment, an imported mesh's).
    pub form: crate::ids::Guid,
    /// The nested instances it is part of, by their GUIDs from the family's down to its own, shared or not (`nested`
    /// is the shared ones' part of it); empty for the family's own forms. What a project's face paint names it by.
    pub path: Vec<crate::ids::Guid>,
}

impl Piece {
    /// `other` taken into it, as one piece: its triangles, its faces (each key once), its heights, its outline seen from
    /// above the hull of both. What a form that makes several solids is where one piece is asked for.
    pub(crate) fn absorb(&mut self, other: Piece) {
        let mut tags = Vec::with_capacity(other.keys.len());
        for key in other.keys {
            let at = self.keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                self.keys.push(key);
                self.keys.len() - 1
            });
            tags.push(at as u32);
        }
        let tagged = self.faces.len() == self.tris.len() && other.faces.len() == other.tris.len();
        if tagged {
            self.faces.extend(other.faces.iter().map(|f| tags.get(*f as usize).copied().unwrap_or_default()));
        } else {
            self.faces.clear();
            self.keys.clear();
        }
        self.tris.extend(other.tris);
        self.caps = self.tris.len();
        self.bottom = self.bottom.min(other.bottom);
        self.top = self.top.max(other.top);
        let points: Vec<P2> = self.outline.iter().chain(&other.outline).copied().collect();
        self.outline = crate::geom::hull(points);
        self.holes.clear();
        self.round = false;
    }
}

/// Where one form lies before any void cuts it: its box in the family's own axes (x along a
/// component's angle, y to its left, z up from its base), which is all a warning about where a form
/// stands needs. [`Family::shapes`] works them out, one per form that builds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Its place in [`Family::forms`], counting from zero.
    pub index: usize,
    pub void: bool,
    pub min: P3,
    pub max: P3,
}

impl Shape {
    /// The box round `tris`, form `index`'s; none for no triangles.
    fn of(index: usize, void: bool, tris: &[[P3; 3]]) -> Option<Shape> {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in tris.iter().flatten() {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        (min[0].is_finite() && max[0].is_finite()).then_some(Shape { index, void, min, max })
    }

    /// Whether it and `other` overlap where all three of them have substance: strictly, a face
    /// touching another's is no overlap, so a void grazing a form cuts nothing.
    pub fn over(&self, other: &Shape) -> bool {
        (0..3).all(|k| self.min[k] < other.max[k] && other.min[k] < self.max[k])
    }

    /// Whether this form crosses into a host wall centred at the family's insertion point in local y.
    fn reaches_wall(&self, origin_y: f64, thickness: f64) -> bool {
        self.max[1] > origin_y - thickness / 2.0 && self.min[1] < origin_y + thickness / 2.0
    }

    /// Whether it lies wholly outside `x` wide each way and `z` tall from `low` up: the box a door's
    /// or a window's opening fills.
    pub fn outside(&self, half_width: f64, low: f64, high: f64) -> bool {
        self.max[0] < -half_width || self.min[0] > half_width || self.max[2] < low || self.min[2] > high
    }
}

/// How deep a formula may nest.
const MAX_DEPTH: usize = 64;
/// Sides a circle's profile is drawn with.
const SEGMENTS: usize = 32;
/// Degrees a symbol's arc turns between the corners it is drawn with.
const ARC_STEP: f64 = 3.75;
/// Points a symbol's line may have, and corners a face read from a file is cut into ears with.
pub const MAX_PROFILE: usize = 64;
/// Formulas one may take from in a row: `A` from `B` from `C`…
pub const MAX_CHAIN: usize = 16;
/// Triangles a family's types may build together.
pub const MAX_BUILT: usize = 400_000;
/// Triangles one form, as a file brings it, may have.
pub const MAX_TRIANGLES: usize = 100_000;

/// Parameters, forms, symbols and types one family may have.
pub const MAX_PARAMETERS: usize = 64;
pub const MAX_FORMS: usize = 256;
pub const MAX_SYMBOLS: usize = 256;
pub const MAX_CONNECTORS: usize = 32;
/// The highest voltage and load a connector may hold: far past any real device, short of overflow.
pub const MAX_VOLTAGE: f64 = 1.0e5;
pub const MAX_LOAD_VA: f64 = 1.0e9;
pub const MAX_TYPES: usize = 1000;
/// The longest formula, in characters.
pub const MAX_FORMULA: usize = 1024;

/// The units a number in a formula may be given in, each with what one of it is in the family's own: lengths in mm, areas in
/// mm², volumes in mm³, and what it makes the number: a length 1, an area 2, a volume 3. An angle's `°` (or `º`) is a degree,
/// as angles already are; feet and inches also take their marks (`imperial.rs`).
const UNITS: [(&str, f64, u8); 16] = [
    ("mm", 1.0, 1),
    ("cm", 10.0, 1),
    ("dm", 100.0, 1),
    ("m", 1000.0, 1),
    ("in", INCH, 1),
    ("ft", FOOT, 1),
    ("mm²", 1.0, 2),
    ("cm²", 100.0, 2),
    ("m²", 1.0e6, 2),
    ("in²", INCH * INCH, 2),
    ("ft²", FOOT * FOOT, 2),
    ("mm³", 1.0, 3),
    ("cm³", 1000.0, 3),
    ("m³", 1.0e9, 3),
    ("in³", INCH * INCH * INCH, 3),
    ("ft³", FOOT * FOOT * FOOT, 3),
];

/// How long the word at the start of `chars` is (a letter, then letters, digits and `_`, `²` and `³` among them); none when
/// it doesn't start with a letter.
fn unit_word(chars: &[char]) -> Option<usize> {
    chars.first().filter(|c| c.is_alphabetic())?;
    Some(chars.iter().take_while(|c| c.is_alphanumeric() || **c == '_').count())
}

/// A formula, read.
#[derive(Clone)]
pub(crate) enum Node {
    /// A number, and what its unit makes it: 0 none, 1 a length, 2 an area, 3 a volume.
    Number(f64, u8),
    /// Text in quotes, which only a schedule's formula holds ([`parse_text`]).
    Text(String),
    Name(String),
    Minus(Box<Node>),
    /// A sum's or a product's first term, then each operator and term after it: flat, so a long one
    /// doesn't nest.
    Chain(Box<Node>, Vec<(char, Node)>),
    Op(char, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}

/// Reads a formula: comparisons over sums over products over powers, which are right-associative.
struct Reader {
    chars: Vec<char>,
    at: usize,
    depth: usize,
    /// Where each number read ends, in order; none for one that says its unit.
    numbers: Vec<Option<usize>>,
    /// Whether it reads text in quotes, `&` and names in brackets too, as a schedule's formulas have.
    text: bool,
}

impl Reader {
    fn new(formula: &str) -> Reader {
        Reader { chars: formula.chars().collect(), at: 0, depth: 0, numbers: Vec::new(), text: false }
    }

    /// The formula from its first character to its last; or why it doesn't read, with where it stopped: a character of it
    /// counted from 1, since what can't be read is worth pointing at, not only naming.
    fn whole(&mut self) -> Result<Node, String> {
        let node = self.compare().map_err(|e| format!("{e} (character {})", self.at + 1))?;
        match self.peek() {
            Some(c) => Err(format!("`{c}` follows where it should end (character {})", self.at + 1)),
            None => Ok(node),
        }
    }

    fn peek(&mut self) -> Option<char> {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        self.chars.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    /// One level deeper; refused past `MAX_DEPTH`, so a hostile formula can't exhaust the stack.
    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err(format!("it's nested too deep (more than {MAX_DEPTH} levels)")) } else { Ok(()) }
    }

    /// The unit a number just read is given in, as what one of it is in the family's own (mm, mm², mm³, degrees), and what it
    /// makes the number (`UNITS`); none, 1.
    /// A word after a number is a unit or nothing a formula may say, since a number is never followed by a name.
    fn unit(&mut self) -> Result<(f64, u8), String> {
        let start = self.at;
        let Some(c) = self.peek() else { return Ok((1.0, 0)) };
        if matches!(c, '°' | 'º') {
            self.at += 1;
            return Ok((1.0, 0));
        }
        if let Some((x, end)) = imperial::mark(&self.chars, start) {
            self.at = end;
            return Ok((x, 1));
        }
        let Some(len) = unit_word(self.chars.get(self.at..).unwrap_or_default()) else {
            self.at = start;
            return Ok((1.0, 0));
        };
        let word: String = self.chars.get(self.at..self.at + len).unwrap_or_default().iter().collect();
        match UNITS.iter().find(|(u, ..)| *u == word) {
            Some((_, x, d)) => {
                self.at += len;
                Ok((*x, *d))
            }
            None => Err(format!("`{word}` isn't a unit a number takes: {}", UNITS.map(|(u, ..)| u).join(", "))),
        }
    }

    /// The number `x` just read, in the unit after it.
    fn united(&mut self, x: f64) -> Result<Node, String> {
        let end = self.at;
        let (unit, d) = self.unit()?;
        if self.at > end {
            return Ok(self.number(x * unit, d));
        }
        self.numbers.push(Some(end));
        Ok(Node::Number(x, 0))
    }

    /// A number that says its unit.
    fn number(&mut self, x: f64, d: u8) -> Node {
        self.numbers.push(None);
        Node::Number(x, d)
    }

    fn compare(&mut self) -> Result<Node, String> {
        self.deeper()?;
        let a = self.joined()?;
        let op = match self.peek() {
            Some('<') => {
                self.at += 1;
                if self.eat('=') { 'l' } else { '<' }
            }
            Some('>') => {
                self.at += 1;
                if self.eat('=') { 'g' } else { '>' }
            }
            Some('=') => {
                self.at += 1;
                '='
            }
            _ => {
                self.depth -= 1;
                return Ok(a);
            }
        };
        let b = self.joined()?;
        self.depth -= 1;
        Ok(Node::Op(op, Box::new(a), Box::new(b)))
    }

    /// Sums joined into one text by `&`, where text is read.
    fn joined(&mut self) -> Result<Node, String> {
        let first = self.sum()?;
        let mut rest = Vec::new();
        while self.text && self.eat('&') {
            rest.push(('&', self.sum()?));
        }
        Ok(if rest.is_empty() { first } else { Node::Chain(Box::new(first), rest) })
    }

    /// Everything up to `end`, which is doubled where it is meant itself.
    fn quoted(&mut self, end: char) -> Result<String, String> {
        let mut out = String::new();
        loop {
            let Some(&c) = self.chars.get(self.at) else { return Err(format!("a `{end}` is missing at its end")) };
            self.at += 1;
            if c != end {
                out.push(c);
            } else if self.chars.get(self.at) == Some(&end) {
                self.at += 1;
                out.push(end);
            } else {
                return Ok(out);
            }
        }
    }

    fn sum(&mut self) -> Result<Node, String> {
        let first = self.product()?;
        let mut rest = Vec::new();
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.at += 1;
            rest.push((op, self.product()?));
        }
        Ok(if rest.is_empty() { first } else { Node::Chain(Box::new(first), rest) })
    }

    fn product(&mut self) -> Result<Node, String> {
        let first = self.power()?;
        let mut rest = Vec::new();
        while let Some(op @ ('*' | '/')) = self.peek() {
            self.at += 1;
            rest.push((op, self.power()?));
        }
        Ok(if rest.is_empty() { first } else { Node::Chain(Box::new(first), rest) })
    }

    fn power(&mut self) -> Result<Node, String> {
        let a = self.unary()?;
        if !self.eat('^') {
            return Ok(a);
        }
        self.deeper()?;
        let b = self.power()?;
        self.depth -= 1;
        Ok(Node::Op('^', Box::new(a), Box::new(b)))
    }

    fn unary(&mut self) -> Result<Node, String> {
        match self.peek() {
            Some(sign @ ('-' | '+')) => {
                self.at += 1;
                self.deeper()?;
                let a = self.unary()?;
                self.depth -= 1;
                Ok(if sign == '-' { Node::Minus(Box::new(a)) } else { a })
            }
            _ => self.atom(),
        }
    }

    fn atom(&mut self) -> Result<Node, String> {
        match self.peek() {
            Some('"') if self.text => {
                self.at += 1;
                self.quoted('"').map(Node::Text)
            }
            Some('[') if self.text => {
                self.at += 1;
                self.quoted(']').map(|n| Node::Name(n.trim().to_string()))
            }
            Some('(') => {
                self.at += 1;
                let a = self.compare()?;
                if self.eat(')') { Ok(a) } else { Err("a `(` isn't closed".into()) }
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let start = self.at;
                if let Some(q) = imperial::quantity(&self.chars, start)? {
                    self.at = q.end;
                    return if q.length { Ok(self.number(q.x, 1)) } else { self.united(q.x) };
                }
                while self.chars.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                    self.at += 1;
                }
                // An exponent: 1e6, 2.5E-3.
                if self.chars.get(self.at).is_some_and(|c| matches!(c, 'e' | 'E')) {
                    let sign = usize::from(self.chars.get(self.at + 1).is_some_and(|c| matches!(c, '+' | '-')));
                    if self.chars.get(self.at + 1 + sign).is_some_and(char::is_ascii_digit) {
                        self.at += 1 + sign;
                        while self.chars.get(self.at).is_some_and(char::is_ascii_digit) {
                            self.at += 1;
                        }
                    }
                }
                let text: String = self.chars.get(start..self.at).unwrap_or_default().iter().collect();
                let x: f64 = text.parse().map_err(|_| format!("`{text}` isn't a number"))?;
                self.united(x)
            }
            // A name may hold spaces, as Revit's do: `Leg Height`.
            Some(c) if c.is_alphabetic() || c == '_' => {
                let start = self.at;
                while self.chars.get(self.at).is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == ' ') {
                    self.at += 1;
                }
                let name: String = self.chars.get(start..self.at).unwrap_or_default().iter().collect::<String>().trim_end().to_string();
                if !self.eat('(') {
                    return Ok(Node::Name(name));
                }
                let mut args = Vec::new();
                if !self.eat(')') {
                    loop {
                        args.push(self.compare()?);
                        if self.eat(')') {
                            break;
                        }
                        if !self.eat(',') {
                            return Err(format!("`{name}(` needs a `,` or a `)`"));
                        }
                    }
                }
                Ok(Node::Call(name, args))
            }
            Some(c) => Err(format!("`{c}` can't start a value there")),
            None => Err("something's missing at its end".into()),
        }
    }
}

fn truth(b: bool) -> f64 {
    if b { 1.0 } else { 0.0 }
}

/// Node `n`'s value: its names' from `get`; an `if` works out only the branch it takes.
fn value(n: &Node, get: &mut dyn FnMut(&str) -> Result<f64, String>) -> Result<f64, String> {
    Ok(match n {
        Node::Number(x, _) => *x,
        Node::Text(s) => return Err(format!("\"{s}\" isn't a number")),
        Node::Name(name) => get(name)?,
        Node::Minus(a) => -value(a, get)?,
        Node::Chain(first, rest) => {
            let mut x = value(first, get)?;
            for (op, n) in rest {
                let y = value(n, get)?;
                x = match op {
                    '+' => x + y,
                    '-' => x - y,
                    '*' => x * y,
                    _ => x / y,
                };
            }
            x
        }
        Node::Op(op, a, b) => {
            let (x, y) = (value(a, get)?, value(b, get)?);
            match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '/' => x / y,
                '^' => x.powf(y),
                '<' => truth(x < y),
                '>' => truth(x > y),
                'l' => truth(x <= y),
                'g' => truth(x >= y),
                // Equal to within float noise, as Revit compares.
                _ => truth((x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0)),
            }
        }
        Node::Call(f, args) => {
            let one = |get: &mut dyn FnMut(&str) -> Result<f64, String>| match args.as_slice() {
                [a] => value(a, get),
                _ => Err(format!("`{f}` takes one value, not {}", args.len())),
            };
            let deg = |x: f64| x.to_radians();
            match f.to_lowercase().as_str() {
                "if" => match args.as_slice() {
                    [c, a, b] => value(if value(c, get)? != 0.0 { a } else { b }, get)?,
                    _ => return Err(format!("`{f}` takes a condition and two values, not {} values", args.len())),
                },
                name @ ("and" | "or" | "min" | "max") => {
                    if args.is_empty() {
                        return Err(format!("`{f}` takes one value or more"));
                    }
                    let xs = args.iter().map(|a| value(a, get)).collect::<Result<Vec<f64>, String>>()?;
                    match name {
                        "and" => truth(xs.iter().all(|x| *x != 0.0)),
                        "or" => truth(xs.iter().any(|x| *x != 0.0)),
                        "min" => xs.iter().copied().fold(f64::INFINITY, f64::min),
                        _ => xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    }
                }
                "not" => truth(one(get)? == 0.0),
                "abs" => one(get)?.abs(),
                "sqrt" => one(get)?.sqrt(),
                "round" => one(get)?.round(),
                // A whole number but for the last bits of its arithmetic is that number: 48" over 16" in millimetres is 3.
                "roundup" => rounded(one(get)?, f64::ceil),
                "rounddown" => rounded(one(get)?, f64::floor),
                "sin" => deg(one(get)?).sin(),
                "cos" => deg(one(get)?).cos(),
                "tan" => deg(one(get)?).tan(),
                "asin" => one(get)?.asin().to_degrees(),
                "acos" => one(get)?.acos().to_degrees(),
                "atan" => one(get)?.atan().to_degrees(),
                "exp" => one(get)?.exp(),
                "ln" => one(get)?.ln(),
                "log" => one(get)?.log10(),
                "pi" if args.is_empty() => std::f64::consts::PI,
                _ => return Err(format!("`{f}` isn't a function: there are {FUNCTIONS}")),
            }
        }
    })
}

/// `x` by `way` (up or down), but to the nearest whole number where it is one within its arithmetic's error.
fn rounded(x: f64, way: fn(f64) -> f64) -> f64 {
    let near = x.round();
    if (x - near).abs() <= 1e-9 * near.abs().max(1.0) { near } else { way(x) }
}

/// The functions a formula calls.
const FUNCTIONS: &str =
    "if, and, or, not, min, max, abs, sqrt, round, roundup, rounddown, sin, cos, tan, asin, acos, atan, exp, ln, log and pi()";

/// Whether function `f` is one there is and takes `n` values; or why not.
pub(crate) fn takes(f: &str, n: usize) -> Result<(), String> {
    let fits = match f.to_lowercase().as_str() {
        "if" => n == 3,
        "and" | "or" | "min" | "max" => n > 0,
        "pi" => n == 0,
        "not" | "abs" | "sqrt" | "round" | "roundup" | "rounddown" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "exp" | "ln"
        | "log" => n == 1,
        _ => return Err(format!("`{f}` isn't a function: there are {FUNCTIONS}")),
    };
    if fits { Ok(()) } else { Err(format!("`{f}` doesn't take {n} values")) }
}

/// The names `formula` reads, in every branch of its `if`s; or why it can't be worked out: it
/// doesn't read, or calls a function there isn't or with the wrong number of values.
pub fn names(formula: &str) -> Result<Vec<String>, String> {
    fn walk(n: &Node, out: &mut Vec<String>) -> Result<(), String> {
        match n {
            Node::Number(..) | Node::Text(_) => {}
            Node::Name(name) if !out.contains(name) => out.push(name.clone()),
            Node::Name(_) => {}
            Node::Minus(a) => walk(a, out)?,
            Node::Chain(first, rest) => {
                walk(first, out)?;
                for (_, n) in rest {
                    walk(n, out)?;
                }
            }
            Node::Op(_, a, b) => {
                walk(a, out)?;
                walk(b, out)?;
            }
            Node::Call(f, args) => {
                takes(f, args.len())?;
                for a in args {
                    walk(a, out)?;
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(&parse(formula)?, &mut out).map_err(|e| format!("formula `{formula}`: {e}"))?;
    Ok(out)
}

/// `formula` worked out, its parameters' values from `get`: numbers, lengths in mm and angles in
/// degrees; a comparison is 1 when it holds, else 0.
pub fn eval(formula: &str, get: &mut dyn FnMut(&str) -> Result<f64, String>) -> Result<f64, String> {
    worked(formula, &parse(formula)?, get)
}

/// `node`, which reads no names, worked out.
pub(crate) fn worked_out(node: &Node) -> Result<f64, String> {
    value(node, &mut |n| Err(format!("`{n}` isn't a number")))
}

/// `formula`, read.
pub(crate) fn parse(formula: &str) -> Result<Node, String> {
    if formula.trim().is_empty() {
        return Err("a formula is empty".into());
    }
    Reader::new(formula).whole().map_err(|e| format!("formula `{formula}`: {e}"))
}

/// `formula`, read as a schedule's is: a family's with text in quotes (`"` doubled inside it), joined by `&`, and names in
/// brackets, which may hold any letter.
pub(crate) fn parse_text(formula: &str) -> Result<Node, String> {
    if formula.trim().is_empty() {
        return Err("a formula is empty".into());
    }
    Reader { text: true, ..Reader::new(formula) }.whole().map_err(|e| format!("formula `{formula}`: {e}"))
}

/// `node` worked out as a family's formula is, its names' values from `get`.
pub(crate) fn worked_node(node: &Node, get: &mut dyn FnMut(&str) -> Result<f64, String>) -> Result<f64, String> {
    let x = value(node, get)?;
    if x.is_finite() { Ok(x) } else { Err(format!("it comes to {x}, which isn't a number")) }
}

/// `formula`, read as `node`, worked out: a number, or why it isn't one.
fn worked(formula: &str, node: &Node, get: &mut dyn FnMut(&str) -> Result<f64, String>) -> Result<f64, String> {
    let said = |e: String| format!("formula `{formula}`: {e}");
    let x = value(node, get).map_err(said)?;
    if x.is_finite() { Ok(x) } else { Err(said(format!("it comes to {x}, which isn't a number"))) }
}

/// Whether `name` is one a formula can say: a letter or `_` first, then letters, digits, `_` and
/// spaces, none at its end; up to `MAX_TEXT` long.
pub fn nameable(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ' ')
        && !name.ends_with(' ')
        && name.chars().count() <= MAX_TEXT
}

/// Why a formula can't say `name`, which none of `parameters` is named, in Revit's words: names are case sensitive, so one that
/// differs from a parameter's in case only is offered.
pub(crate) fn not_a_parameter(name: &str, parameters: &[Parameter]) -> String {
    let near = parameters.iter().find(|p| p.name.to_lowercase() == name.to_lowercase());
    let near = near.map(|p| format!(" (the family has `{}`)", p.name)).unwrap_or_default();
    format!("the following is not a valid parameter: {name}. Note that parameter names are case sensitive{near}.")
}

fn computed_value(kind: Kind, number: f64) -> Result<Val, String> {
    Ok(match kind {
        Kind::Currency => Val::Currency(Currency::rounded(number)?),
        Kind::Integer => Val::Number(number.round()),
        _ => Val::Number(number),
    })
}

/// A stored value read as parameter `p` holds it.
pub(crate) fn read(p: &Parameter, v: &Value) -> Result<Val, String> {
    let bad = |what: &str| format!("parameter `{}` holds {what}, not {v}", p.name);
    match p.kind {
        Kind::MultilineText => match v {
            Value::Null => Ok(Val::Text(String::new())),
            Value::String(s) => multiline(s).map(Val::Text),
            _ => Err(bad("multiline text")),
        },
        Kind::Image => parameter_values::image_value(v).map(|s| s.map_or(Val::Empty, |k| Val::Text(k.to_string()))),
        Kind::Currency => Currency::from_value(v).map(Val::Currency).map_err(|e| format!("parameter `{}`: {e}", p.name)),
        Kind::Material => match v {
            Value::String(s) => Ok(Val::Text(s.clone())),
            Value::Null => Ok(Val::Text(String::new())),
            _ => Err(bad("a material's name")),
        },
        Kind::YesNo => match v {
            Value::Bool(b) => Ok(Val::Number(truth(*b))),
            Value::Null => Ok(Val::Number(0.0)),
            v => v.as_f64().filter(|x| x.is_finite()).map(|x| Val::Number(truth(x != 0.0))).ok_or_else(|| bad("yes or no")),
        },
        Kind::Length | Kind::Number | Kind::Angle | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow => match v {
            Value::Null => Ok(Val::Number(0.0)),
            v => v.as_f64().filter(|x| x.is_finite()).map(Val::Number).ok_or_else(|| bad("a number")),
        },
        Kind::Integer => match v {
            Value::Null => Ok(Val::Number(0.0)),
            v => v
                .as_f64()
                .filter(|x| x.is_finite() && x.fract() == 0.0 && x.abs() <= MAX_INTEGER)
                .map(Val::Number)
                .ok_or_else(|| bad("a whole number")),
        },
        Kind::Text | Kind::Url => {
            let (most, what) = if p.kind == Kind::Url { (MAX_URL, "a URL") } else { (MAX_TEXT, "text") };
            match v {
                Value::Null => Ok(Val::Text(String::new())),
                Value::String(t) if t.chars().count() <= most && !t.chars().any(char::is_control) => Ok(Val::Text(t.clone())),
                _ => Err(format!("parameter `{}` holds {what} on one line, up to {most} characters, not {v}", p.name)),
            }
        }
        // A family the family nests and one of its types, or none: which, `Family::choice_ok` says.
        Kind::FamilyType => match v {
            Value::Null => Ok(Val::no_choice()),
            Value::Object(o) if o.len() == 2 => match (o.get("family").and_then(Value::as_str), o.get("type").and_then(Value::as_str)) {
                (Some(f), Some(t)) if valid_choice_names(f, t) => Ok(Val::Choice { family: f.to_string(), type_name: t.to_string() }),
                _ => Err(choice_shape(p, v)),
            },
            _ => Err(choice_shape(p, v)),
        },
    }
}

/// Whether these two names can be supplied as a Family Type parameter value.
fn valid_choice_names(family: &str, ty: &str) -> bool {
    !family.is_empty() && [family, ty].into_iter().all(|name| name.chars().count() <= MAX_TEXT && !name.chars().any(char::is_control))
}

/// Why `v` isn't a value family type parameter `p` holds.
fn choice_shape(p: &Parameter, v: &Value) -> String {
    let mut shown = v.to_string();
    if shown.chars().count() > 80 {
        shown = shown.chars().take(80).collect::<String>() + "…";
    }
    format!(
        "parameter `{}` is a family type: its value is a family it nests and one of its types, {{\"family\": …, \"type\": …}} \
         (names of up to {MAX_TEXT} characters on one line), or null, not {shown}",
        p.name
    )
}

/// The node a family type parameter's formula (T24) comes to: another family type parameter's name, or `if(condition, one,
/// other)` of two such, nested; the condition read as any formula is.
fn choice_node<'a>(n: &'a Node, get: &mut dyn FnMut(&str) -> Result<Val, String>) -> Result<&'a str, String> {
    match n {
        Node::Name(name) => Ok(name),
        Node::Call(f, args) if f.eq_ignore_ascii_case("if") => match args.as_slice() {
            [c, a, b] => {
                let x = value(c, &mut |n: &str| match get(n)? {
                    Val::Number(x) => Ok(x),
                    Val::Currency(n) => Ok(n.number()),
                    _ => Err(format!("`{n}` isn't a number")),
                })?;
                choice_node(if x != 0.0 { a } else { b }, get)
            }
            _ => Err(format!("`{f}` takes a condition and two values, not {} values", args.len())),
        },
        _ => Err(CHOICE.into()),
    }
}

/// What a family type parameter's formula may be.
const CHOICE: &str = "a family type's formula picks among family type parameters of its category: another's name, or \
     `if(condition, one, other)`";

/// The family type parameter family type formula `formula` picks for the values `get` gives: its name.
pub fn choose(formula: &str, get: &mut dyn FnMut(&str) -> Result<Val, String>) -> Result<String, String> {
    choice_node(&parse(formula)?, get).map(str::to_string)
}

/// Every family type parameter family type formula `formula` may pick, in each branch of its `if`s; or why it is no choice
/// formula (a number, a sum, a function but `if`).
pub fn choice_arms(formula: &str) -> Result<Vec<String>, String> {
    fn walk(n: &Node, out: &mut Vec<String>) -> Result<(), String> {
        match n {
            Node::Name(name) => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
                Ok(())
            }
            Node::Call(f, args) if f.eq_ignore_ascii_case("if") && args.len() == 3 => {
                walk(&args[1], out)?;
                walk(&args[2], out)
            }
            _ => Err(CHOICE.into()),
        }
    }
    let mut out = Vec::new();
    walk(&parse(formula)?, &mut out)?;
    Ok(out)
}

/// The largest whole number an integer parameter holds: past it, a float no longer counts every one.
pub const MAX_INTEGER: f64 = 9_007_199_254_740_992.0;

/// `formula` with every name in it that is `from` said `to` instead: names as the formula reader reads them (a name may hold
/// spaces, so `Door Width` is not `Width`), and never a function's.
pub fn renamed_in_formula(formula: &str, from: &str, to: &str) -> String {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        if c.is_ascii_digit() || c == '.' {
            // A number, with its exponent: `1e6` holds no name `e6`.
            let start = at;
            while chars.get(at).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                at += 1;
            }
            if chars.get(at).is_some_and(|c| matches!(c, 'e' | 'E')) {
                let sign = usize::from(chars.get(at + 1).is_some_and(|c| matches!(c, '+' | '-')));
                if chars.get(at + 1 + sign).is_some_and(char::is_ascii_digit) {
                    at += 1 + sign;
                    while chars.get(at).is_some_and(char::is_ascii_digit) {
                        at += 1;
                    }
                }
            }
            // Its unit, which is no name: `2 m` holds no parameter `m`.
            let mut end = at;
            while chars.get(end).is_some_and(|c| c.is_whitespace()) {
                end += 1;
            }
            if let Some(len) = unit_word(&chars[end..]) {
                at = end + len;
            }
            out.extend(&chars[start..at]);
        } else if c.is_alphabetic() || c == '_' {
            let start = at;
            while chars.get(at).is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == ' ') {
                at += 1;
            }
            let run: String = chars[start..at].iter().collect();
            let name = run.trim_end();
            let call = chars[at..].iter().find(|c| !c.is_whitespace()) == Some(&'(');
            if name == from && !call {
                out.push_str(to);
                out.push_str(&run[name.len()..]);
            } else {
                out.push_str(&run);
            }
        } else {
            out.push(c);
            at += 1;
        }
    }
    out
}

/// A label's `value` with each `{from}` said `{to}`.
fn renamed_in_label(value: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| c + open) else { break };
        out.push_str(&rest[..=open]);
        let inner = &rest[open + 1..close];
        out.push_str(if inner.trim() == from { to } else { inner });
        out.push('}');
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

impl Family {
    /// Whether it is a two-dimensional annotation family, drawn on sheets and flat views.
    pub fn is_annotation(&self) -> bool {
        self.category.is_annotation()
    }

    /// Whether it is two-dimensional: an annotation family, a detail item or a title block ([`Category::is_paper`]).
    pub fn is_paper(&self) -> bool {
        self.category.is_paper()
    }

    /// Whether it is a detail item, as Revit's Detail Components: a Generic Annotation with `scale_with_view` off, so its
    /// millimetres are the model's and it is drawn at the size of what it shows in the building. One category serves both
    /// (Discussion #617): the Detail Component tool, line-based placing and the detail draw order are this kind's.
    pub fn is_detail_item(&self) -> bool {
        self.is_annotation() && !self.scale_with_view
    }

    /// Whether it is placed in a view as an `Annotation` element ([`Category::is_symbol`]).
    pub fn is_symbol(&self) -> bool {
        self.category.is_symbol()
    }

    /// Whether a unit of it is a paper millimetre in a view, so that it grows with the view's scale: a Generic Annotation's
    /// `scale_with_view`. A detail item's is always the model's; a component's too.
    pub fn paper_scale(&self) -> bool {
        self.is_paper() && self.scale_with_view
    }

    /// Whether `name` is one its formulas and labels may say though it isn't one of its parameters: a door's or a window's
    /// Wall Thickness, and a title block's sheet and project parameters ([`title_block::is_built_in`]).
    pub fn built_in(&self, name: &str) -> bool {
        (self.category.hosted() && name == WALL) || (self.is_title_block() && title_block::is_built_in(name))
    }

    /// Whether its formulas and labels may say `name`: one of its parameters, or one it works out ([`Family::built_in`]).
    pub fn reads(&self, name: &str) -> bool {
        self.parameters.iter().any(|p| p.name == name) || self.built_in(name)
    }

    /// Whether its millimetres are its paper's or the model's.
    pub fn space(&self) -> Space {
        if self.is_paper() && !self.is_detail_item() { Space::Annotation } else { Space::Model }
    }

    /// Each material it names, given to `f`, which may put another in its place: its material parameters' values, its
    /// types' values of them, and its forms' materials (a form made of a material parameter names that, which is no
    /// material's name).
    pub fn material_refs_mut(&mut self, f: &mut dyn FnMut(&mut String)) {
        let params: BTreeSet<String> = self.parameters.iter().filter(|p| p.kind == Kind::Material).map(|p| p.name.clone()).collect();
        for p in self.parameters.iter_mut().filter(|p| p.kind == Kind::Material) {
            if let Value::String(m) = &mut p.value {
                f(m);
            }
        }
        for values in self.types.values_mut() {
            for (k, v) in values.iter_mut() {
                if let (true, Value::String(m)) = (params.contains(k), v) {
                    f(m);
                }
            }
        }
        if let Some(d) = &mut self.adaptive {
            for node in
                d.nodes.iter_mut().filter(|n| n.is_form() && !n.appearance.material.is_empty() && !params.contains(&n.appearance.material))
            {
                f(&mut node.appearance.material);
            }
        }
        for form in self.forms.iter_mut().filter(|x| !x.material.is_empty() && !params.contains(&x.material)) {
            f(&mut form.material);
        }
        // Its forms' paint, as their own materials.
        for paint in
            self.forms.iter_mut().flat_map(|x| x.paint.iter_mut()).filter(|p| !p.material.is_empty() && !params.contains(&p.material))
        {
            f(&mut paint.material);
        }
        // Its nested families' own, at every depth, and the materials its instances name that are no parameter of its.
        for i in 0..self.nested_instances.len() {
            let materials = self.instance_materials(i);
            for (k, e) in self.nested_instances[i].params.iter_mut() {
                if let Expr::Formula(m) = e
                    && materials.contains(k)
                    && !params.contains(m)
                {
                    f(m);
                }
            }
        }
        for n in &mut self.nested {
            n.family.material_refs_mut(f);
        }
    }

    /// The parameters nested instance `i` sets that are its family's materials.
    fn instance_materials(&self, i: usize) -> Vec<String> {
        let Some(inst) = self.nested_instances.get(i) else { return Vec::new() };
        let families = self.instance_families(inst);
        inst.params.keys().filter(|k| families.iter().any(|n| n.family.material_parameter(k))).cloned().collect()
    }

    /// Parameter `old` named `new` everywhere the family names it: the parameter itself, its types' values, and every
    /// formula and reference to it (the parameters' formulas, the forms' sizes, materials and `visible`, the symbols' sizes,
    /// `visible` and `{label}` text, the connectors' values, and the adaptive definition's formulas and forms' materials:
    /// [`crate::adaptive::Definition::rename_parameter`]). Every part of a family that holds a formula or names a
    /// parameter must be walked here, so a rename never leaves one behind: a new such part adds its arm. The library
    /// entry (its GUID) and the components' values are the model's to follow (`Library::renamed`).
    pub fn rename_parameter(&mut self, old: &str, new: &str) {
        // Adaptive: every formula of its points and forms (what "=" ties to a parameter), and its forms made of a material
        // parameter.
        let material = self.material_parameter(old);
        if let Some(d) = &mut self.adaptive {
            d.rename_parameter(old, new, material, &|f| renamed_in_formula(f, old, new));
        }
        let mut expr = |e: &mut Expr| {
            if let Expr::Formula(f) = e {
                *f = renamed_in_formula(f, old, new);
            }
        };
        for p in &mut self.parameters {
            if p.name == old {
                p.name = new.to_string();
            }
            if let Some(f) = &mut p.formula {
                *f = renamed_in_formula(f, old, new);
            }
        }
        for values in self.types.values_mut() {
            if let Some(v) = values.remove(old) {
                values.insert(new.to_string(), v);
            }
        }
        self.profile.iter_mut().flat_map(sketch::FormLine::exprs_mut).for_each(&mut expr);
        self.webs.iter_mut().flat_map(|w| [&mut w.bottom, &mut w.top]).for_each(&mut expr);
        // A form's code reads it by name (`p.Old`, `p["Old"]`): the names it has now, to read the code's by.
        let names: Vec<String> = self.parameters.iter().map(|p| p.name.clone()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        for form in &mut self.forms {
            if !form.code.is_empty() {
                form.code = code::renamed(&form.code, old, new, &names);
            }
            form.all_lines_mut().flat_map(sketch::FormLine::exprs_mut).for_each(&mut expr);
            form.sweep.iter_mut().flat_map(forms::Swept::exprs_mut).for_each(&mut expr);
            [&mut form.from, &mut form.to].into_iter().for_each(&mut expr);
            form.visible.iter_mut().for_each(&mut expr);
            if form.material == old {
                form.material = new.to_string();
            }
            for paint in form.paint.iter_mut().filter(|p| p.material == old) {
                paint.material = new.to_string();
            }
        }
        for sym in &mut self.symbols {
            sym.line.iter_mut().flatten().for_each(&mut expr);
            if let Some(a) = &mut sym.arc {
                a.centre.iter_mut().chain([&mut a.radius, &mut a.from, &mut a.to]).for_each(&mut expr);
            }
            sym.curve.iter_mut().flat_map(|c| c.exprs_mut()).for_each(&mut expr);
            if let Some(l) = &mut sym.text {
                l.at.iter_mut().chain([&mut l.height]).chain(l.wrap.iter_mut()).chain(l.angle.iter_mut()).for_each(&mut expr);
                l.value = renamed_in_label(&l.value, old, new);
                for p in l.parts.iter_mut().filter(|p| p.parameter == old) {
                    p.parameter = new.to_string();
                }
            }
            if let Some(d) = &mut sym.dot {
                d.centre.iter_mut().chain([&mut d.radius]).for_each(&mut expr);
            }
            if let Some(f) = &mut sym.fill {
                f.exprs_mut().for_each(&mut expr);
            }
            if let Some(t) = &mut sym.revisions {
                t.exprs_mut().for_each(&mut expr);
            }
            sym.flip.iter_mut().flat_map(|a| a.at.iter_mut()).for_each(&mut expr);
            sym.visible.iter_mut().for_each(&mut expr);
        }
        self.room_calculation_point.iter_mut().flatten().for_each(&mut expr);
        self.drawing_area.iter_mut().flatten().flatten().for_each(&mut expr);
        self.arrays.iter_mut().flat_map(groups::GroupArray::exprs_mut).for_each(&mut expr);
        for d in &mut self.dimensions {
            if d.label.as_deref() == Some(old) {
                d.label = Some(new.to_string());
            }
        }
        // A pivot's angle (F7d).
        for piv in self.lines.iter_mut().filter_map(|l| l.pivot.as_mut()).chain(self.planes.iter_mut().filter_map(|p| p.pivot.as_mut())) {
            if piv.parameter.as_deref() == Some(old) {
                piv.parameter = Some(new.to_string());
            }
        }
        // Its nested instances' places and the host parameters their "=" names: a word parameter's by its whole name.
        for i in 0..self.nested_instances.len() {
            let words: Vec<String> = self.instance_words(&self.nested_instances[i]).into_iter().map(String::from).collect();
            let inst = &mut self.nested_instances[i];
            if inst.label.as_deref() == Some(old) {
                inst.label = Some(new.to_string());
            }
            inst.at.iter_mut().chain([&mut inst.offset, &mut inst.angle]).chain(inst.visible.iter_mut()).for_each(&mut expr);
            for (k, e) in inst.params.iter_mut() {
                match e {
                    Expr::Formula(f) if words.contains(k) => {
                        if f == old {
                            *f = new.to_string();
                        }
                    }
                    e => expr(e),
                }
            }
        }
        for c in &mut self.connectors {
            [&mut c.voltage, &mut c.power_factor].into_iter().for_each(&mut expr);
            match &mut c.load_va {
                Load::One(e) => expr(e),
                Load::PerPhase(es) => es.iter_mut().for_each(&mut expr),
            }
        }
    }

    /// Whether `name` is one of its material parameters.
    pub fn material_parameter(&self, name: &str) -> bool {
        self.parameters.iter().any(|p| p.name == name && p.kind == Kind::Material)
    }

    /// The materials it names: its material parameters' values, its types', and its forms' own.
    pub fn materials(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for p in self.parameters.iter().filter(|p| p.kind == Kind::Material) {
            out.extend(p.value.as_str());
            out.extend(self.types.values().filter_map(|t| t.get(&p.name)).filter_map(Value::as_str));
        }
        out.extend(self.forms.iter().filter(|f| !self.material_parameter(&f.material)).map(|f| f.material.as_str()));
        out.extend(self.forms.iter().flat_map(|f| &f.paint).filter(|p| !self.material_parameter(&p.material)).map(|p| p.material.as_str()));
        if let Some(d) = &self.adaptive {
            out.extend(
                d.nodes
                    .iter()
                    .filter(|n| n.is_form() && !self.material_parameter(&n.appearance.material))
                    .map(|n| n.appearance.material.as_str()),
            );
        }
        for (i, inst) in self.nested_instances.iter().enumerate() {
            let materials = self.instance_materials(i);
            for (k, e) in &inst.params {
                if let Expr::Formula(m) = e
                    && materials.contains(k)
                    && !self.material_parameter(m)
                {
                    out.push(m.as_str());
                }
            }
        }
        for n in &self.nested {
            out.extend(n.family.materials());
        }
        out.retain(|m| !m.is_empty());
        out
    }

    /// Its parameters' values for type `type_name`, a component's `instance` values over them, and
    /// its formulas worked out; a hosted family's in a wall of the usual thickness.
    pub fn values(&self, type_name: &str, instance: &BTreeMap<String, Value>) -> Result<BTreeMap<String, Val>, String> {
        self.values_in(type_name, instance, DEFAULT_WALL)
    }

    /// [`Family::values`], with a hosted family's wall `wall` mm thick: what its formulas read as `Wall Thickness`.
    pub fn values_in(&self, type_name: &str, instance: &BTreeMap<String, Value>, wall: f64) -> Result<BTreeMap<String, Val>, String> {
        self.values_seeded(type_name, instance, wall, &BTreeMap::new())
    }

    /// [`Family::values_in`], with `seeds` taken as some of its parameters' values over its type's and its own: what a host's
    /// nested instance sets them to (Revit's "=" on a nested family's parameters).
    pub fn values_seeded(
        &self,
        type_name: &str,
        instance: &BTreeMap<String, Value>,
        wall: f64,
        seeds: &BTreeMap<String, Val>,
    ) -> Result<BTreeMap<String, Val>, String> {
        let set = self.types.get(type_name).ok_or_else(|| {
            let names: Vec<&str> = self.types.keys().map(String::as_str).collect();
            format!("type `{type_name}` doesn't exist (there are: {})", names.join(", "))
        })?;
        let mut inputs = BTreeMap::new();
        if self.category.hosted() {
            inputs.insert(WALL.to_string(), Val::Number(wall));
        }
        inputs.extend(seeds.iter().map(|(k, v)| (k.clone(), v.clone())));
        self.resolved_values(set, instance, inputs)
    }

    fn resolved_values(
        &self,
        set: &BTreeMap<String, Value>,
        instance: &BTreeMap<String, Value>,
        inputs: BTreeMap<String, Val>,
    ) -> Result<BTreeMap<String, Val>, String> {
        let mut done = inputs.clone();
        for p in &self.parameters {
            self.resolve(&p.name, set, instance, &mut done, &mut Vec::new())?;
        }
        // A reporting parameter a dimension measures is what it measures, and the formulas that read it are worked out again
        // over it; no label reads one (`check_dimensions`), so the dimensions come out the same.
        let reported = self.reported(&done);
        if !reported.is_empty() {
            done = inputs;
            done.extend(reported.into_iter().map(|(name, v)| (name, Val::Number(v))));
            for p in &self.parameters {
                self.resolve(&p.name, set, instance, &mut done, &mut Vec::new())?;
            }
        }
        if !done.contains_key(OPENING_AREA) {
            let area = self.host_void_area(&done).or_else(|| {
                // A door or a window with no void of its own takes the rectangle of its Width and Height from the wall.
                self.category.hosted().then(|| match (done.get(WIDTH), done.get(HEIGHT)) {
                    (Some(Val::Number(w)), Some(Val::Number(h))) => w * h,
                    _ => 0.0,
                })
            });
            if let Some(area) = area.filter(|a| a.is_finite() && *a > 0.0) {
                done.insert(OPENING_AREA.to_string(), Val::Number(area));
            }
        }
        Ok(done)
    }

    /// Parameter `name`'s value, and those it takes from, into `done`; `path`, the formulas being
    /// worked out, catches one that comes back to itself.
    fn resolve(
        &self,
        name: &str,
        set: &BTreeMap<String, Value>,
        instance: &BTreeMap<String, Value>,
        done: &mut BTreeMap<String, Val>,
        path: &mut Vec<String>,
    ) -> Result<Val, String> {
        if let Some(v) = done.get(name) {
            return Ok(v.clone());
        }
        let p = self.parameters.iter().find(|p| p.name == name).ok_or_else(|| not_a_parameter(name, &self.parameters))?;
        if path.iter().any(|n| n == name) {
            return Err(format!("`{name}`'s formula comes back to itself"));
        }
        let v = match &p.formula {
            Some(_) if path.len() >= MAX_CHAIN => {
                return Err(format!("`{name}` takes from formulas taking from more than {MAX_CHAIN} others in a row: nested too deep"));
            }
            // A family type's: the one of its category another family type parameter, as its `if`s pick, holds (T24).
            Some(f) if p.kind == Kind::FamilyType => {
                path.push(name.to_string());
                let picked = choose(f, &mut |n: &str| self.resolve(n, set, instance, done, path));
                let v = picked.and_then(|q| match self.parameters.iter().find(|x| x.name == q) {
                    Some(x) if x.kind == Kind::FamilyType && x.of == p.of => self.resolve(&q, set, instance, done, path),
                    _ => Err(format!("`{q}` isn't a family type parameter of its category: {CHOICE}")),
                });
                path.pop();
                v.map_err(|e| format!("parameter `{name}`: {e}"))?
            }
            // A currency reference carries its stored decimal intact. Arithmetic still uses the numeric formula evaluator.
            Some(f)
                if p.kind == Kind::Currency
                    && nameable(f.trim())
                    && self.parameters.iter().any(|q| q.kind == Kind::Currency && q.name == f.trim()) =>
            {
                path.push(name.to_string());
                let result = self.resolve(f.trim(), set, instance, done, path);
                path.pop();
                result.map_err(|e| format!("parameter `{name}`: {e}"))?
            }
            Some(f) => {
                path.push(name.to_string());
                let x = eval(f, &mut |n: &str| match self.resolve(n, set, instance, done, path)? {
                    Val::Number(x) => Ok(x),
                    Val::Currency(n) => Ok(n.number()),
                    Val::Text(_) | Val::Empty | Val::Choice { .. } => {
                        let kind = self.parameters.iter().find(|q| q.name == n).map_or(Kind::Material, |q| q.kind);
                        Err(format!("`{n}` is {}, not a number", kind.said()))
                    }
                });
                path.pop();
                let x = x.map_err(|e| format!("parameter `{name}`: {e}"))?;
                // A whole number's formula rounds half away from zero, as Revit's does.
                computed_value(p.kind, x)?
            }
            None => read(p, if p.instance { instance.get(name) } else { set.get(name) }.unwrap_or(&p.value))?,
        };
        done.insert(name.to_string(), v.clone());
        Ok(v)
    }

    /// How IFC writes a component of it: [`Category::ifc`], with its kind's predefined type where it says one. A generic family
    /// that remembers the class it came in as writes that class, and its predefined type where IFC4 has it for the class (else
    /// none defined; nothing for a class with none); a proxy that names it, for a class IFC4 doesn't have.
    pub fn ifc(&self) -> (Cow<'static, str>, Cow<'static, str>, Option<Cow<'static, str>>) {
        if let Some(m) = self.remembered() {
            let object = m.object_type.clone().map(Cow::Owned);
            return match crate::ifc::classes::class(&m.class) {
                Some(c) if c.3.is_empty() => (c.0.into(), "".into(), object),
                Some(c) => {
                    let p = m.predefined.as_deref().filter(|p| crate::ifc::classes::takes(c, p)).unwrap_or("NOTDEFINED");
                    (c.0.into(), format!(".{p}.").into(), object)
                }
                None => ("IFCBUILDINGELEMENTPROXY".into(), ".USERDEFINED.".into(), Some(object.unwrap_or_else(|| m.class.clone().into()))),
            };
        }
        let (class, predefined, object) = self.category.ifc();
        let kind = self.kind.as_deref().and_then(|k| self.category.kinds().iter().find(|(n, _)| *n == k)).map(|(_, t)| *t);
        (class.into(), kind.unwrap_or(predefined).into(), object.map(Cow::Borrowed))
    }

    /// The IFC class it remembers, where it is a generic family or of a category that holds products of many classes
    /// ([`Category::SORTED`]): what its components go out as; or a profile family's Export to IFC As: what the sweeps of it
    /// go out as.
    pub fn remembered(&self) -> Option<&IfcClass> {
        self.ifc
            .as_ref()
            .filter(|_| matches!(self.category, Category::Generic | Category::Profile) || Category::SORTED.contains(&self.category))
    }

    /// Whether it's sound: its parameters named once each, so formulas can say them, and holding
    /// what their kinds hold; its types setting only the type parameters no formula works out; its
    /// materials in the library (`has_material`); and every type building.
    pub fn check(&self, has_material: &dyn Fn(&str) -> bool) -> Result<(), String> {
        self.check_in(has_material, &mut Vec::new(), &mut 0)
    }

    /// [`Family::check`], within a tree of nested families: `chain` the names of the families it is nested in, `total` the
    /// nested definitions counted so far ([`nested`]).
    pub(crate) fn check_in(&self, has_material: &dyn Fn(&str) -> bool, chain: &mut Vec<String>, total: &mut usize) -> Result<(), String> {
        if let Some(definition) = &self.adaptive {
            definition.check()?;
        }
        if let Some(source) = &self.source {
            source.check()?;
        }
        for (what, n, most) in [
            ("parameters", self.parameters.len(), MAX_PARAMETERS),
            ("forms", self.forms.len(), MAX_FORMS),
            // A title block draws a whole sheet's stamp: as many as a CAD drawing read into one may hold.
            ("symbols", self.symbols.len(), self.most_symbols()),
            ("connectors", self.connectors.len(), MAX_CONNECTORS),
            ("types", self.types.len(), MAX_TYPES),
        ] {
            if n > most {
                // Lines that meet end to end may be one symbol (`family/join.rs`).
                let fix = if what == "symbols" {
                    ": join the lines that meet (`join_lines`, or Join into Polyline in its editor), or draw fewer"
                } else {
                    ""
                };
                return Err(format!("it has {n} {what}, more than the {most} a family holds{fix}"));
            }
        }
        if self.types.is_empty() {
            return Err("it needs a type: add one to `types`".into());
        }
        if self.is_paper() {
            if self.is_title_block() && !self.model_lines.is_empty() {
                return Err("a title block is two-dimensional: use symbols instead of model_lines".into());
            }
            if !self.forms.is_empty() {
                let what = if self.is_title_block() {
                    "a title block"
                } else if self.is_detail_item() {
                    "a detail item"
                } else {
                    "an annotation family"
                };
                return Err(format!("{what} is two-dimensional: it has no forms or connectors"));
            }
            for (what, present) in [
                ("connectors", !self.connectors.is_empty()),
                ("adaptive", self.adaptive.is_some()),
                ("operation", self.operation.is_some()),
                ("work_plane_based", self.work_plane_based),
                ("default_elevation", self.default_elevation != 0.0),
                ("cut_with_voids_when_loaded", self.cut_with_voids_when_loaded),
            ] {
                if present {
                    return Err(format!("an annotation family is two-dimensional: it has no `{what}`"));
                }
            }
            if self.symbols.iter().any(|s| s.fill.as_ref().is_some_and(|f| f.pattern.is_some())) {
                return Err("an annotation family's fill is drawn as its filled region `type` says: leave `pattern` out".into());
            }
        }
        if let Some(kind) = &self.kind {
            let kinds = self.category.kinds();
            if !kinds.iter().any(|(k, _)| k == kind) {
                let shown: String = kind.chars().take(40).collect();
                let names: Vec<&str> = kinds.iter().map(|(k, _)| *k).collect();
                return Err(if names.is_empty() {
                    format!("`kind` `{shown}`: a family of this category has no kinds; leave `kind` out")
                } else {
                    format!("`kind` is one of {}, not `{shown}`", names.join(", "))
                });
            }
        }
        if let Some(m) = &self.ifc {
            m.check()?;
        }
        self.check_profiles()?;
        self.check_webs()?;
        self.check_planes()?;
        self.check_dimensions()?;
        self.check_pivots()?;
        // A sectional or roller door is a gate's: no window opens that way.
        if self.category == Category::Window
            && let Some(op) = self.operation.filter(|op| op.industrial())
        {
            return Err(format!("`operation` `{}` is a door's, a gate's; a window family takes another", op.name()));
        }
        if self.category.hosted() {
            for name in [WIDTH, HEIGHT] {
                if !self.parameters.iter().any(|p| p.name == name && p.kind == Kind::Length && !p.reporting) {
                    return Err(format!("a door or window family needs a length parameter `{name}`: the size of the opening it makes"));
                }
            }
            if self.parameters.iter().any(|p| p.name == WALL) {
                return Err(format!("`{WALL}` is the wall's, which a door or a window reads; name the parameter otherwise"));
            }
        }
        // A column is as tall as its levels say, each its own: its forms read it as `Height`.
        if self.category == Category::Column
            && !self
                .parameters
                .iter()
                .any(|p| p.name == HEIGHT && p.kind == Kind::Length && p.instance && p.formula.is_none() && !p.reporting)
        {
            return Err(format!(
                "a column family needs an instance length parameter `{HEIGHT}` with no formula: each column's levels say how tall it is"
            ));
        }
        let material_ok = |who: &str, m: &str| {
            if m.is_empty() || has_material(m) {
                Ok(())
            } else {
                Err(format!("{who}: material `{m}` isn't in the library; add it with `material`"))
            }
        };
        let long = |f: &str| f.chars().count() > MAX_FORMULA;
        let mut names = BTreeSet::new();
        for p in &self.parameters {
            let who = format!("parameter `{}`", p.name);
            if !nameable(&p.name) {
                return Err(format!("{who}: a name starts with a letter and holds letters, digits, `_` and spaces, up to {MAX_TEXT}"));
            }
            if !names.insert(p.name.as_str()) {
                return Err(format!("{who} is named twice"));
            }
            match (&p.formula, p.kind) {
                (Some(_), Kind::Material) => return Err(format!("{who}: a material takes no formula")),
                // A family type's picks among those of its category (T24).
                (Some(f), Kind::FamilyType) if !long(f) => {
                    for q in choice_arms(f).map_err(|e| format!("{who}: {e}"))? {
                        match self.parameters.iter().find(|x| x.name == q) {
                            Some(x) if x.kind == Kind::FamilyType && x.of == p.of => {}
                            Some(x) if x.kind == Kind::FamilyType => {
                                return Err(format!("{who}: its formula picks `{q}`, a family type of another category: {CHOICE}"));
                            }
                            _ => return Err(format!("{who}: its formula picks `{q}`, which isn't a family type parameter: {CHOICE}")),
                        }
                    }
                }
                (Some(_), k) if k.text() && k != Kind::FamilyType => return Err(format!("{who}: {} takes no formula", k.said())),
                (Some(f), _) if long(f) => return Err(format!("{who}: its formula is longer than {MAX_FORMULA} characters")),
                _ => {}
            }
            p.check_own(&who)?;
            if let (Kind::Material, Val::Text(m)) = (p.kind, read(p, &p.value)?) {
                material_ok(&who, &m)?;
            }
        }
        // A shared parameter's GUID is one parameter: two of one family never hold it.
        for (i, p) in self.parameters.iter().enumerate() {
            if let Some(q) = p.shared.and_then(|g| self.parameters[..i].iter().find(|q| q.shared == Some(g))) {
                return Err(format!(
                    "parameters `{}` and `{}` are shared with one GUID; a shared parameter is one of them",
                    q.name, p.name
                ));
            }
        }
        for (t, set) in &self.types {
            let who = format!("type `{t}`");
            if t.trim().is_empty() || t.chars().count() > MAX_TEXT {
                return Err(format!("{who}: a type needs a name, up to {MAX_TEXT} characters"));
            }
            for (k, v) in set {
                let p = self.parameters.iter().find(|p| p.name == *k).ok_or_else(|| format!("{who}: `{k}` isn't one of its parameters"))?;
                if p.instance {
                    return Err(format!("{who}: `{k}` is an instance parameter; each component sets its own"));
                }
                if let Some(f) = p.driven() {
                    return Err(format!(
                        "{who}: `{k}` is worked out by its formula `{f}`; change the formula, or take it away to set `{k}`"
                    ));
                }
                if p.reporting {
                    return Err(format!("{who}: `{k}` is a reporting parameter: its dimension says what it is, and nothing sets it"));
                }
                if let (Kind::Material, Val::Text(m)) = (p.kind, read(p, v)?) {
                    material_ok(&who, &m)?;
                }
            }
        }
        // Its family type parameters' values, each a family it nests of its category (T24).
        self.check_choices()?;
        for (i, form) in self.forms.iter().enumerate() {
            let who = format!("form {}", i + 1);
            let ways = usize::from(form.boundary().next().is_some() || form.routed())
                + usize::from(!form.mesh.is_empty())
                + usize::from(!form.code.is_empty());
            if ways != 1 {
                return Err(format!("{who}: it takes a `sketch` (or its `profile` or `circle`), a `mesh` or `code`, one of them"));
            }
            if form.cuts.is_some() && !form.void {
                return Err(format!("{who}: `cuts` says what a void cuts; a solid form cuts nothing, so leave it out"));
            }
            if form.revolves() && !form.mesh.is_empty() {
                return Err(format!("{who}: a `mesh` is as it is; an `axis` turns a `sketch`, a `profile` or a `circle`"));
            }
            if form.sketch.len() > sketch::MAX_SKETCH {
                return Err(format!("{who}: its sketch has {} lines, more than {}", form.sketch.len(), sketch::MAX_SKETCH));
            }
            forms::check_kind(form).map_err(|e| format!("{who}: {e}"))?;
            if form.mesh.is_empty() && form.code.is_empty() {
                self.frame(&form.host).map_err(|e| format!("{who}: its host: {e}"))?;
            }
            if !self.parameters.iter().any(|p| p.name == form.material && p.kind == Kind::Material) {
                material_ok(&who, &form.material)?;
            }
            self.check_paint(form, &who, &material_ok)?;
            let used = form.sweep.iter().flat_map(forms::Swept::exprs);
            let mut exprs =
                form.all_lines().flat_map(sketch::FormLine::exprs).chain([&form.from, &form.to]).chain(&form.visible).chain(used);
            if exprs.any(|e| matches!(e, Expr::Formula(f) if long(f))) {
                return Err(format!("{who}: a formula of it is longer than {MAX_FORMULA} characters"));
            }
        }
        cutting::check_cutting(&self.forms)?;
        self.check_routes()?;
        if let Some(definition) = &self.adaptive {
            for node in &definition.nodes {
                if node.is_form()
                    && !node.appearance.void
                    && !self.parameters.iter().any(|p| p.name == node.appearance.material && p.kind == Kind::Material)
                {
                    material_ok(&node.id, &node.appearance.material)?;
                }
            }
        }
        for (i, y) in self.symbols.iter().enumerate() {
            let Some(label) = &y.text else { continue };
            // A label's parts: each a parameter of the family's, its words on one line without braces.
            if label.parts.len() > MAX_LABEL_PARTS {
                return Err(format!("symbol {}: its label has {} parts; a label shows up to {MAX_LABEL_PARTS}", i + 1, label.parts.len()));
            }
            for (k, p) in label.parts.iter().enumerate() {
                let said = |e: String| format!("symbol {}: its label's part {}: {e}", i + 1, k + 1);
                if !self.reads(&p.parameter) {
                    let there: Vec<&str> = self.parameters.iter().map(|q| q.name.as_str()).collect();
                    return Err(said(format!(
                        "`{}` isn't one of the family's parameters; it has {}",
                        p.parameter,
                        if there.is_empty() { "none".to_string() } else { there.join(", ") }
                    )));
                }
                part_words(p).map_err(said)?;
            }
            for name in fields(&label.value).map_err(|e| format!("symbol {}: {e}", i + 1))? {
                if !self.reads(name) {
                    return Err(format!("symbol {}: its text `{{{name}}}`: {}", i + 1, not_a_parameter(name, &self.parameters)));
                }
            }
        }
        crate::subcategory::check_family(self.category.graphics_category(), &self.subcategories, &self.line_patterns)?;
        // A symbol's or a form's subcategory: one of its category's built-in ones, or of its own.
        let not_a_subcategory = |who: String, name: &str| {
            let parent = self.category.graphics_category();
            let has: Vec<&str> =
                crate::graphics::subcategories(parent).map(|s| s.name).chain(self.subcategories.iter().map(|s| s.name.as_str())).collect();
            let shown: String = name.chars().take(40).collect();
            format!(
                "{who}: its subcategory `{shown}` isn't one of its category's ({}); leave it out to draw it in the category",
                if has.is_empty() { "it has none".to_string() } else { has.join(", ") }
            )
        };
        let model_styles = self.model_lines.iter().enumerate().map(|(i, l)| ("model line", i, &l.subcategory));
        let symbol_styles = self.symbols.iter().enumerate().map(|(i, y)| ("symbol", i, &y.subcategory));
        for (part, i, subcategory) in model_styles.chain(symbol_styles) {
            let Some(name) = subcategory else { continue };
            if self.subcategory_key(name).is_none() {
                return Err(not_a_subcategory(format!("{part} {}", i + 1), name));
            }
        }
        for (i, form) in self.forms.iter().enumerate() {
            let Some(name) = &form.subcategory else { continue };
            if form.void {
                return Err(format!("form {}: a void is never drawn, so it has no subcategory; leave it out", i + 1));
            }
            if self.subcategory_key(name).is_none() {
                return Err(not_a_subcategory(format!("form {}", i + 1), name));
            }
        }
        let symbol_exprs = self.symbols.iter().flat_map(|y| {
            let label = y.text.iter().flat_map(|l| l.at.iter().chain([&l.height]).chain(&l.wrap).chain(&l.angle));
            let dot = y.dot.iter().flat_map(|c| c.centre.iter().chain([&c.radius]));
            y.line
                .iter()
                .flatten()
                .chain(&y.visible)
                .chain(y.arc.iter().flat_map(|c| c.centre.iter().chain([&c.radius, &c.from, &c.to])))
                .chain(y.curve.iter().flat_map(|c| c.exprs()))
                .chain(label)
                .chain(dot)
                .chain(y.fill.iter().flat_map(Fill::exprs))
                .chain(y.revisions.iter().flat_map(revision_table::RevisionTable::exprs))
                .chain(y.flip.iter().flat_map(|a| &a.at))
        });
        if symbol_exprs.into_iter().any(|e| matches!(e, Expr::Formula(f) if long(f))) {
            return Err(format!("a formula of a symbol is longer than {MAX_FORMULA} characters"));
        }
        for (i, y) in self.symbols.iter().enumerate() {
            if let Some(v) = y.visibility {
                v.check_symbol().map_err(|e| format!("symbol {}: {e}", i + 1))?;
            }
            if let Some(fill) = &y.fill
                && let Some(name) = &fill.type_name
            {
                if fill.pattern.is_some() {
                    return Err(format!("symbol {}: a fill uses either a region type or a fill pattern", i + 1));
                }
                if name.trim().is_empty() || name.chars().count() > crate::model::MAX_TEXT || name.chars().any(char::is_control) {
                    return Err(format!(
                        "symbol {}: its fill type is a name of up to {} characters on one line",
                        i + 1,
                        crate::model::MAX_TEXT
                    ));
                }
            }
            self.check_symbol_host(y).map_err(|e| format!("symbol {}: {e}", i + 1))?;
            if let Some(p) = y.fill.as_ref().and_then(|f| f.pattern.as_ref())
                && (p.trim().is_empty() || p.chars().count() > crate::graphics::MAX_NAME)
            {
                return Err(format!(
                    "symbol {}: its fill's `pattern` names a fill pattern in 1 to {} characters; leave it out to fill it solid",
                    i + 1,
                    crate::graphics::MAX_NAME
                ));
            }
        }
        self.check_flip_arrows()?;
        annotation::check_text_types(self)?;
        self.check_styles()?;
        self.check_groups()?;
        if self.is_paper() {
            annotation::check(self)?;
        }
        self.check_title_block()?;
        self.check_options()?;
        self.check_connectors()?;
        self.check_routing()?;
        self.check_nested(has_material, chain, total)?;
        // Each formula read once across the types; past what a family may build, refused.
        let (mut read, mut built, mut cuts) = (HashMap::new(), 0, csg::Meter::default());
        let mut solving = constraints::Meter::default();
        let mut meter = nested::Meter::default();
        let has_choice_trials = self.nested_instances.iter().any(|instance| !instance.params.is_empty())
            || (self.has_nested_cutters() && self.nested_instances.iter().any(|instance| instance.label.is_some()));
        let mut choice_triangles = HashMap::new();
        for (t, set) in &self.types {
            let pieces = self
                .values(t, &BTreeMap::new())
                .and_then(|v| {
                    self.marks_metered(&v, None, &mut meter)?;
                    // An annotation family's marks are its paper's: its regions closed for the type as a component's are.
                    if self.is_paper() {
                        annotation::marks(self, &v)?;
                    }
                    self.check_dimensions_for(&v)?;
                    self.check_pivot_values(&v)?;
                    // Its dimensions solved for the type: what they hold built where they put it.
                    let flexed = self.flexed_with(&v, &mut solving).map_err(|e| e.to_string())?;
                    if has_choice_trials {
                        // A trial reads the type's authored inputs again with a different choice selected. Formula outputs
                        // can change with that choice. An omitted input and its explicit default describe the same trial.
                        let inputs: Vec<_> = self
                            .parameters
                            .iter()
                            .filter(|p| !p.instance && p.formula.is_none())
                            .map(|p| self::read(p, set.get(&p.name).unwrap_or(&p.value)).map(ChoiceTrialInput::from))
                            .collect::<Result<_, _>>()?;
                        match choice_triangles.entry(inputs) {
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                let before = built;
                                self.check_bound_choices(&flexed, t, &v, &mut meter, &mut built)?;
                                entry.insert(built - before);
                            }
                            std::collections::hash_map::Entry::Occupied(entry) => {
                                // The geometry still counts towards the total across all host types.
                                built += *entry.get();
                                if built > MAX_BUILT {
                                    return Err(format!(
                                        "its types and their bound family type choices build more than {MAX_BUILT} triangles together"
                                    ));
                                }
                            }
                        }
                    }
                    let mut pieces = match flexed {
                        Cow::Borrowed(_) => self.build_with_nested(&v, &mut read, &mut cuts, &mut meter)?,
                        Cow::Owned(f) => f.build_with_nested(&v, &mut HashMap::new(), &mut cuts, &mut meter)?,
                    };
                    pieces.shrink_to_fit();
                    // What a form's code names its shapes' materials by is the library's, as a form's own is.
                    for piece in pieces.iter().filter(|p| p.nested.is_empty() && !p.form.is_nil()) {
                        if let Some(i) = self.forms.iter().position(|f| f.guid == piece.form && !f.code.is_empty()) {
                            material_ok(&format!("form {}: its code", i + 1), &piece.material)?;
                        }
                    }
                    Ok(pieces)
                })
                .map_err(|e| format!("type `{t}`: {e}"))?;
            built += pieces.iter().map(|p| p.tris.len()).sum::<usize>();
            if built > MAX_BUILT {
                return Err(format!("its types build more than {MAX_BUILT} triangles together"));
            }
        }
        #[cfg(test)]
        meter.record_validation();
        Ok(())
    }

    /// Whether its connectors are sound: at most one `power`; each kind with its system, its poles and its numbers
    /// in range, for every type.
    fn check_connectors(&self) -> Result<(), String> {
        if self.connectors.iter().filter(|c| c.kind == ConnectorKind::Power).count() > 1 {
            return Err("it has two power connectors: keep one, a device draws its load through one".into());
        }
        let long = |e: &Expr| matches!(e, Expr::Formula(f) if f.chars().count() > MAX_FORMULA);
        for (i, c) in self.connectors.iter().enumerate() {
            let who = format!("connector {}", i + 1);
            if c.classification.chars().count() > MAX_TEXT || c.name.chars().count() > MAX_TEXT {
                return Err(format!("{who}: its name or classification is longer than {MAX_TEXT} characters"));
            }
            let placed = c.at.iter().flatten().chain(c.direction.iter().flatten()).chain(c.size.iter()).chain(&c.width).chain(&c.depth);
            if placed.into_iter().any(long) {
                return Err(format!("{who}: a formula of it is longer than {MAX_FORMULA} characters"));
            }
            let kind = c.kind.word();
            let domains = || Domain::of(c.kind).iter().map(|d| d.word()).collect::<Vec<_>>().join(", ");
            match (c.kind.carrier(), c.domain) {
                (None, Some(_)) => {
                    return Err(format!(
                        "{who}: a `domain` is a pipe's, a duct's, a tray's or a conduit's connector's, not a {kind} one's"
                    ));
                }
                (Some(_), Some(d)) if !Domain::of(c.kind).contains(&d) => {
                    return Err(format!("{who}: a {kind} connector's domain is one of {}, not {}", domains(), d.word()));
                }
                _ => {}
            }
            if !matches!(c.kind, ConnectorKind::Duct | ConnectorKind::Tray) && (c.shape.is_some() || c.width.is_some() || c.depth.is_some())
            {
                return Err(format!(
                    "{who}: a `shape`, a `width` and a `depth` are a duct's or a tray's connector's; a {kind} one is round, its `size` its diameter"
                ));
            }
            if c.kind.electrical() {
                if c.flow != Flow::Both {
                    return Err(format!("{who}: a `flow` is a pipe's, data's or earthing's connector's, not an electrical device's"));
                }
                if c.size.is_some() {
                    return Err(format!("{who}: a `size` is a pipe's, data's or earthing's connector's, not an electrical device's"));
                }
            } else {
                if c.system.is_some() {
                    return Err(format!("{who}: a `system` is a power or a switch connector's, not a {:?} one's", c.kind).to_lowercase());
                }
                if c.at.is_none() {
                    return Err(format!("{who}: a pipe, data or earthing connector needs `at`, where it is in the family's axes"));
                }
                if !matches!(&c.load_va, Load::One(Expr::Number(x)) if *x == 0.0) {
                    return Err(format!("{who}: only a power connector carries a load; leave `load_va` out"));
                }
            }
            if let Some(carrier) = c.kind.carrier() {
                // A fitting's or an accessory's takes the domain of the run it joins, as its system is the run's. A tray's
                // and a conduit's may carry none: a tray carries power and data side by side.
                let run = carrier.noun();
                if c.domain.is_none()
                    && matches!(c.kind, ConnectorKind::Pipe | ConnectorKind::Duct)
                    && self.category.fitting_of() != Some(carrier)
                {
                    return Err(format!(
                        "{who}: a {kind} connector needs its `domain`: {} (only a {run} fitting's or accessory's takes its {run}'s)",
                        domains()
                    ));
                }
                if c.direction.is_none() {
                    return Err(format!("{who}: a {kind} connector needs its `direction`, the way the {run} leaves it"));
                }
                match c.shape.unwrap_or_default() {
                    ConnectorShape::Round => {
                        if c.size.is_none() {
                            return Err(format!("{who}: a round {kind} connector needs its `size`, its diameter (mm)"));
                        }
                        if c.width.is_some() || c.depth.is_some() {
                            return Err(format!(
                                "{who}: a round {kind} connector takes a `size`, its diameter, not a `width` or a `depth`"
                            ));
                        }
                    }
                    ConnectorShape::Rect | ConnectorShape::Oval => {
                        if c.width.is_none() || c.depth.is_none() {
                            return Err(format!("{who}: a rectangular or an oval connector needs its `width` and its `depth` (mm)"));
                        }
                        if c.size.is_some() {
                            return Err(format!("{who}: a rectangular or an oval connector takes a `width` and a `depth`, not a `size`"));
                        }
                    }
                }
            }
            let loads: &[Expr] = match &c.load_va {
                Load::One(e) => std::slice::from_ref(e),
                Load::PerPhase(v) => v,
            };
            if [&c.voltage, &c.power_factor].into_iter().chain(loads).any(long) {
                return Err(format!("{who}: a formula of it is longer than {MAX_FORMULA} characters"));
            }
            match (c.kind, c.system) {
                (ConnectorKind::Power, Some(ConnectorSystem::PowerBalanced | ConnectorSystem::PowerUnbalanced))
                | (ConnectorKind::Switch, Some(ConnectorSystem::Switch)) => {}
                (ConnectorKind::Power, _) => {
                    return Err(format!("{who}: a power connector's system is `power-balanced` or `power-unbalanced`"));
                }
                (ConnectorKind::Switch, _) => {
                    return Err(format!("{who}: a switch connector's system is `switch`"));
                }
                _ => {}
            }
            if !(1..=3).contains(&c.poles) {
                return Err(format!("{who}: poles are 1, 2 or 3, not {}", c.poles));
            }
            if let Load::PerPhase(v) = &c.load_va
                && (c.system != Some(ConnectorSystem::PowerUnbalanced) || v.len() != usize::from(c.poles))
            {
                return Err(format!(
                    "{who}: a load per phase is a list of one for each pole ({}) on a `power-unbalanced` connector; a balanced one takes a single load",
                    c.poles
                ));
            }
        }
        for t in self.types.keys() {
            self.connector_values(t, &BTreeMap::new()).map_err(|e| format!("type `{t}`: {e}"))?;
        }
        Ok(())
    }

    /// Its connectors, worked out for type `type_name` and a component's `instance` values.
    pub fn connector_values(&self, type_name: &str, instance: &BTreeMap<String, Value>) -> Result<Vec<ConnectorValues>, String> {
        self.connector_values_seeded(type_name, instance, &BTreeMap::new())
    }

    /// [`Family::connector_values`], with `seeds` taken as some of its parameters' values over its type's and the instance's
    /// ([`Family::values_seeded`]): what the fitting contract's check and the solver set a fitting's sizes and angle by.
    pub fn connector_values_seeded(
        &self,
        type_name: &str,
        instance: &BTreeMap<String, Value>,
        seeds: &BTreeMap<String, Val>,
    ) -> Result<Vec<ConnectorValues>, String> {
        if self.connectors.is_empty() {
            return Ok(Vec::new());
        }
        let values = self.values_seeded(type_name, instance, DEFAULT_WALL, seeds)?;
        let mut read = HashMap::new();
        let mut out = Vec::new();
        for (i, c) in self.connectors.iter().enumerate() {
            let who = format!("connector {}", i + 1);
            let said = |what: &str, e: String| format!("{who}: its {what}: {e}");
            let voltage = number(&c.voltage, &values, &mut read).map_err(|e| said("voltage", e))?;
            let power_factor = number(&c.power_factor, &values, &mut read).map_err(|e| said("power factor", e))?;
            let by_phase = match &c.load_va {
                Load::One(e) => {
                    let all = number(e, &values, &mut read).map_err(|e| said("load", e))?;
                    if c.kind == ConnectorKind::Switch {
                        if all != 0.0 {
                            return Err(format!("{who}: a switch carries no load; leave `load_va` out"));
                        }
                        Vec::new()
                    } else {
                        vec![all / f64::from(c.poles.max(1)); usize::from(c.poles)]
                    }
                }
                Load::PerPhase(v) => {
                    v.iter().map(|e| number(e, &values, &mut read).map_err(|e| said("load", e))).collect::<Result<_, _>>()?
                }
            };
            if c.kind == ConnectorKind::Power {
                if voltage <= 0.0 || voltage > MAX_VOLTAGE {
                    return Err(format!("{who}: its voltage is {voltage} V; it takes more than 0 and up to {MAX_VOLTAGE}"));
                }
                if power_factor <= 0.0 || power_factor > 1.0 {
                    return Err(format!("{who}: its power factor is {power_factor}; it takes more than 0 and up to 1"));
                }
                if let Some(x) = by_phase.iter().find(|x| !(0.0..=MAX_LOAD_VA).contains(*x)) {
                    return Err(format!("{who}: its load is {x} VA; it takes 0 up to {MAX_LOAD_VA}"));
                }
            }
            let at = match &c.at {
                None => None,
                Some(v) => Some(point(v, &values, &mut read).map_err(|e| said("place", e))?),
            };
            let direction = match &c.direction {
                None => None,
                Some(v) => {
                    let d = point(v, &values, &mut read).map_err(|e| said("direction", e))?;
                    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    if len < 1e-9 {
                        return Err(format!("{who}: its direction has no length: give the way it faces"));
                    }
                    Some(d.map(|x| x / len))
                }
            };
            let mut sizes = [None; 3];
            for (k, (what, e)) in [("size", &c.size), ("width", &c.width), ("depth", &c.depth)].into_iter().enumerate() {
                let Some(e) = e else { continue };
                let x = number(e, &values, &mut read).map_err(|e| said(what, e))?;
                if x <= 0.0 || x > MAX_CONNECTOR_SIZE {
                    return Err(format!("{who}: its {what} is {x} mm; it takes more than 0 and up to {MAX_CONNECTOR_SIZE}"));
                }
                sizes[k] = Some(x);
            }
            let [size, width, depth] = sizes;
            out.push(ConnectorValues {
                id: c.id,
                guid: c.guid,
                name: c.name.clone(),
                kind: c.kind,
                system: c.system,
                domain: c.domain,
                flow: c.flow,
                at,
                direction,
                size,
                shape: c.shape.unwrap_or_default(),
                width,
                depth,
                poles: c.poles,
                voltage,
                load_va: by_phase.iter().sum(),
                load_va_by_phase: by_phase,
                power_factor,
                classification: c.classification.clone(),
            });
        }
        Ok(out)
    }

    fn has_nested_cutters(&self) -> bool {
        !self.nested_instances.is_empty()
            && self.nested.iter().any(NestedFamily::can_cut_host)
            && self.forms.iter().any(|form| !form.void && !form.cutting_only)
    }

    /// The flexed host's own solids followed by the visible pieces of its nested instances.
    pub(crate) fn build_with_nested<'a>(
        &'a self,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
        cuts: &mut csg::Meter,
        meter: &mut nested::Meter,
    ) -> Result<Vec<Piece>, String> {
        if self.has_nested_cutters() {
            return self.build_cut_by_nested(values, read, cuts, meter);
        }
        let mut pieces = self.build(&MeshKernel, values, read, cuts)?;
        pieces.extend(self.nested_pieces(values, meter)?);
        Ok(pieces)
    }

    /// Its visible forms' solids, sized by `values`, less what its voids cut.
    pub fn pieces(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Piece>, String> {
        self.pieces_at(values, None)
    }

    /// Build [`Family::pieces`] at the requested tolerance, retrying at the default tolerance on a build error.
    pub fn pieces_fine(&self, values: &BTreeMap<String, Val>, fineness: Fineness) -> Result<Vec<Piece>, String> {
        match fineness.scoped(|| self.pieces(values)) {
            Err(_) if fineness != Fineness::DEFAULT => Fineness::DEFAULT.scoped(|| self.pieces(values)),
            built => built,
        }
    }

    pub fn pieces_at(&self, values: &BTreeMap<String, Val>, placement: Option<&crate::adaptive::Placement>) -> Result<Vec<Piece>, String> {
        self.pieces_metered(values, placement, &mut nested::Meter::default())
    }

    /// [`Family::pieces_at`], its nested instances' builds counted by `meter`, shared by the whole tree.
    pub(crate) fn pieces_metered(
        &self,
        values: &BTreeMap<String, Val>,
        placement: Option<&crate::adaptive::Placement>,
        meter: &mut nested::Meter,
    ) -> Result<Vec<Piece>, String> {
        let flexed = self.flexed(values).map_err(|e| e.to_string())?;
        let mut pieces = flexed.build_with_nested(values, &mut HashMap::new(), &mut csg::Meter::default(), meter)?;
        if let Some(definition) = &self.adaptive {
            pieces.extend(definition.evaluate(values, placement.unwrap_or(&definition.preview)).pieces());
        }
        Ok(pieces)
    }

    /// The marks of its visible symbols, sized by `values`, in its own axes: an arc as a polyline of short chords, a label
    /// a label as its anchor (lettered by [`lettering`] where it is placed), a dot as it is.
    pub fn marks(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Mark>, String> {
        Ok(self.marks_tagged(values)?.into_iter().map(|(m, ..)| m).collect())
    }

    /// The subcategory key (`dooropening`, `lighting:lens`) a symbol naming `name` is drawn in: the one of its category's
    /// subcategories that is called so, in any case, else the one of its own ([`Family::subcategories`]); none for a name
    /// neither has.
    pub fn subcategory_key(&self, name: &str) -> Option<&'static str> {
        let parent = self.category.graphics_category();
        if let Some(s) = crate::graphics::subcategories(parent).find(|s| s.name.eq_ignore_ascii_case(name.trim())) {
            return Some(s.key);
        }
        let wanted = name.trim().to_lowercase();
        self.subcategories
            .iter()
            .any(|s| s.name.trim().to_lowercase() == wanted)
            .then(|| crate::subcategory::intern(&crate::subcategory::key(parent, name)))
    }

    /// [`Family::marks`], each with the subcategory key it is drawn in (none, its category).
    pub fn marks_tagged(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Tagged>, String> {
        self.marks_metered(values, None, &mut nested::Meter::default())
    }

    /// [`Family::marks_tagged`] that a view at detail level `detail` draws: each symbol's Visibility Settings, a nested
    /// instance's over its family's symbols, and with none Medium and Fine ([`visibility::SYMBOL_DEFAULT`]).
    pub fn marks_in(&self, values: &BTreeMap<String, Val>, detail: crate::graphics::Detail) -> Result<Vec<Tagged>, String> {
        self.marks_metered(values, Some(detail), &mut nested::Meter::default())
    }

    /// Its model lines (FE-15) for `values`, in its own axes: where its constraints put what they are drawn on; those its
    /// Visibility Settings show in a plan at `detail` (`plan`), else at `detail` in any view; every one when `detail` is none.
    /// Each with the subcategory key it is drawn in (`dooropening`; none, its category).
    pub fn model_line_segments(
        &self,
        values: &BTreeMap<String, Val>,
        detail: Option<crate::graphics::Detail>,
        plan: bool,
    ) -> Vec<TaggedModelLine> {
        self.model_line_parts(values)
            .into_iter()
            .filter(|(_, vis, _)| model_line_shown(*vis, detail, plan))
            .map(|(ends, _, sub)| (ends, sub))
            .collect()
    }

    /// Every one of its model lines for `values`, in its own axes where its constraints put what they are drawn on, with its
    /// Visibility Settings and the subcategory key it is drawn in: what a view that asks the settings itself draws from (a
    /// section's, an elevation's or a 3D view's picture).
    pub fn model_line_parts(&self, values: &BTreeMap<String, Val>) -> Vec<ModelLinePart> {
        if self.model_lines.is_empty() {
            return Vec::new();
        }
        let Ok(flexed) = self.flexed(values) else { return Vec::new() };
        flexed
            .model_lines
            .iter()
            .map(|l| ([l.start, l.end], l.visibility, l.subcategory.as_deref().and_then(|n| self.subcategory_key(n))))
            .collect()
    }

    /// [`Family::marks_tagged`], at `detail` if it says (else every symbol), its nested instances' counted by `meter`.
    pub(crate) fn marks_metered(
        &self,
        values: &BTreeMap<String, Val>,
        detail: Option<crate::graphics::Detail>,
        meter: &mut nested::Meter,
    ) -> Result<Vec<Tagged>, String> {
        let mut read = HashMap::new();
        let mut out = Vec::new();
        // An array's items but the first: its group's symbols drawn again where each stands.
        let copies = if self.arrays.is_empty() { HashMap::new() } else { self.arrayed(values)? };
        for i in 0..self.symbols.len() {
            let Some((mark, sub, colour)) = self.symbol_read(i, values, detail, &mut read)? else { continue };
            if let Some(motions) = self.symbols.get(i).and_then(|s| copies.get(&s.guid)) {
                out.extend(motions.iter().map(|r| (mark.map(|p| r.map(p)), sub, colour)));
            }
            out.push((mark, sub, colour));
        }
        out.extend(self.nested_marks(values, detail, meter)?);
        Ok(out)
    }

    /// Symbol `i` as a plan at `detail` (else at any) draws it, sized by `values`, in the family's axes: what a front end
    /// outlines it by where it is selected or boxed. None where its Visible or its Visibility Settings leave it out, or where
    /// it has no place in the list.
    pub fn symbol_mark(
        &self,
        i: usize,
        values: &BTreeMap<String, Val>,
        detail: Option<crate::graphics::Detail>,
    ) -> Result<Option<Mark>, String> {
        Ok(self.symbol_read(i, values, detail, &mut HashMap::new())?.map(|(mark, ..)| mark))
    }

    /// What a point picked on the family's plan snaps to among its symbols, each by its place in the list: a line by its
    /// points, an arc as an arc (its ends, middle, centre and quadrants, not the chords it is drawn with), a dot as its
    /// circle, a region by its rings, a text or a label by its point; an array's items with its first. Then its nested
    /// instances' marks, which are no symbol's (`None`). A symbol its Visible leaves out lends nothing.
    pub fn snap_shapes<'a>(&'a self, values: &BTreeMap<String, Val>) -> Result<Vec<(Option<usize>, SnapShape)>, String> {
        use crate::curves::Curve;
        let copies = if self.arrays.is_empty() { HashMap::new() } else { self.arrayed(values)? };
        let mut read = HashMap::new();
        let mut out = Vec::new();
        let of_mark = |mark: &Mark| -> Vec<SnapShape> {
            match mark {
                Mark::Line { pts, .. } if pts.len() >= 2 => {
                    vec![SnapShape::Curve(Curve::Poly { points: pts.clone(), arcs: Vec::new(), closed: false })]
                }
                Mark::Line { .. } => Vec::new(),
                Mark::Dot { centre, radius } => vec![SnapShape::Curve(Curve::Circle { centre: *centre, radius: *radius })],
                Mark::Label { at, .. } => vec![SnapShape::Anchor(*at)],
                // A region by its sketch's lines, as a drafting region's: an arc as an arc, not the chords it is filled with.
                Mark::Fill { shape, .. } => shape.lines.iter().map(|l| SnapShape::Curve(l.curve.clone())).collect(),
            }
        };
        for i in 0..self.symbols.len() {
            let sym = &self.symbols[i];
            let said = |e: String| format!("symbol {}: {e}", i + 1);
            let shapes = match self.symbol_read(i, values, None, &mut read)? {
                // An arc by its centre and its two angles, which its chords would lose.
                Some(_) if let Some(c) = &sym.arc => {
                    let mut n = |e: &'a Expr| number(e, values, &mut read).map_err(said);
                    let (centre, r, from, to) = (P2(n(&c.centre[0])?, n(&c.centre[1])?), n(&c.radius)?, n(&c.from)?, n(&c.to)?);
                    let at = |deg: f64| {
                        let (s, c) = deg.to_radians().sin_cos();
                        P2(centre.0 + r * c, centre.1 + r * s)
                    };
                    if (to - from).abs() >= 360.0 - 1e-9 {
                        vec![SnapShape::Curve(Curve::Circle { centre, radius: r })]
                    } else {
                        vec![SnapShape::Curve(Curve::arc(at(from), at(to), to - from))]
                    }
                }
                // An ellipse or a spline as itself: its axes' ends, its centre and its points.
                Some(_) if let Some(c) = &sym.curve => {
                    let mut n = |e: &'a Expr| number(e, values, &mut read).map_err(said);
                    vec![SnapShape::Curve(c.curve(&mut n)?)]
                }
                Some((mark, ..)) => {
                    let mut shapes = of_mark(&mark);
                    // An annotation family's text of a box given both ways: its sides and corners, as a rectangle's.
                    if self.is_paper()
                        && let Some(l) = &sym.text
                        && let (Some(w), Some(h)) = (&l.wrap, &l.box_height)
                    {
                        let mut n = |e: &'a Expr| number(e, values, &mut read).map_err(said);
                        let (w, h, at) = (n(w)?, n(h)?, P2(n(&l.at[0])?, n(&l.at[1])?));
                        let angle = match &l.angle {
                            Some(a) => n(a)?,
                            None => 0.0,
                        };
                        if w > 0.0 && h > 0.0 {
                            let points = annotation::text_box(at, l.align, l.valign, w, h, angle).to_vec();
                            shapes.push(SnapShape::Curve(Curve::Poly { points, arcs: Vec::new(), closed: true }));
                        }
                    }
                    shapes
                }
                // An annotation family's region, which `annotation::marks` draws: its rings as they stand.
                None if self.is_paper()
                    && let Some(f) = &sym.fill =>
                {
                    let mut n = |e: &'a Expr| number(e, values, &mut read).map_err(said);
                    if let Some(v) = &sym.visible
                        && n(v)? == 0.0
                    {
                        continue;
                    }
                    f.lines(&mut n)?.into_iter().map(|l| SnapShape::Curve(l.curve)).collect()
                }
                // A title block's revision table: its rules, by their ends and along them.
                None if let Some(t) = &sym.revisions => {
                    let mut n = |e: &'a Expr| number(e, values, &mut read).map_err(said);
                    if let Some(v) = &sym.visible
                        && n(v)? == 0.0
                    {
                        continue;
                    }
                    let rule = |m: annotation::PaperMark| match m {
                        annotation::PaperMark::Line { pts, .. } => of_mark(&Mark::Line { pts, style: None }),
                        _ => Vec::new(),
                    };
                    t.marks(self, values, None, &mut n)?.into_iter().flat_map(rule).collect()
                }
                None => continue,
            };
            if let Some(motions) = copies.get(&sym.guid) {
                for r in motions {
                    out.extend(shapes.iter().map(|s| (Some(i), s.moved(|p| r.map(p)))));
                }
            }
            out.extend(shapes.into_iter().map(|s| (Some(i), s)));
        }
        for (mark, ..) in self.nested_marks(values, None, &mut nested::Meter::default())? {
            out.extend(of_mark(&mark).into_iter().map(|s| (None, s)));
        }
        Ok(out)
    }

    /// [`Family::symbol_mark`] with its subcategory, `read` holding the formulas read already. None for one an elevation draws.
    fn symbol_read<'a>(
        &'a self,
        i: usize,
        values: &BTreeMap<String, Val>,
        detail: Option<crate::graphics::Detail>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Option<Tagged>, String> {
        let Some((mark, sub, color)) = self.symbol_drawn(i, values, detail, read)? else { return Ok(None) };
        let Some(sym) = self.symbols.get(i) else { return Ok(None) };
        let mark = self.in_plan(sym, mark).map_err(|e| format!("symbol {}: {e}", i + 1))?;
        Ok(mark.map(|mark| (mark, sub, color)))
    }

    /// Symbol `i` in the axes of what it is drawn on, as [`Family::symbol_read`] reads it.
    fn symbol_drawn<'a>(
        &'a self,
        i: usize,
        values: &BTreeMap<String, Val>,
        detail: Option<crate::graphics::Detail>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Option<Tagged>, String> {
        let Some(sym) = self.symbols.get(i) else { return Ok(None) };
        let said = |e: String| format!("symbol {}: {e}", i + 1);
        sym.check_kind().map_err(said)?;
        // A flip arrow is drawn where it is placed, the Family Editor, at every detail level, and in no project's plan.
        if let Some(a) = &sym.flip {
            let shown = match &sym.visible {
                Some(v) => number(v, values, read).map_err(said)? != 0.0,
                None => true,
            };
            let at = P2(number(&a.at[0], values, read).map_err(said)?, number(&a.at[1], values, read).map_err(said)?);
            let mark = crate::flips::FlipArrow::glyph(a.way, at);
            return Ok((shown && self.samples).then_some((mark, None, Some(crate::flips::INK))));
        }
        // An annotation family's fill is `annotation::marks`' to draw, as its filled region type says; and a title block's table.
        if (sym.fill.is_some() || sym.revisions.is_some()) && self.is_paper() {
            return Ok(None);
        }
        if let Some(v) = &sym.visible
            && number(v, values, read).map_err(said)? == 0.0
        {
            return Ok(None);
        }
        if let Some(d) = detail
            && !sym.visibility.unwrap_or(visibility::SYMBOL_DEFAULT).at(d)
        {
            return Ok(None);
        }
        let sub = sym.subcategory.as_deref().and_then(|n| self.subcategory_key(n));
        let color = sym.color;
        let mut n = |e: &'a Expr| number(e, values, read).map_err(said);
        if let Some(c) = &sym.dot {
            let (centre, r) = (P2(n(&c.centre[0])?, n(&c.centre[1])?), n(&c.radius)?);
            if r <= 0.0 {
                return Err(said(format!("its dot has radius {r}; it needs a radius above zero")));
            }
            return Ok(Some((Mark::Dot { centre, radius: r }, sub, color)));
        }
        if let Some(f) = &sym.fill {
            // Closed as a drafting filled region's sketch is: lines that don't close, cross or overlap are refused.
            let shape = f.shape(&mut n).map_err(said)?;
            let (type_name, pattern, style) = (f.type_name.clone(), f.pattern.clone(), sym.style.clone());
            let mark = Mark::Fill { shape, type_name, pattern, style, origin: P2(0.0, 0.0), x: P2(1.0, 0.0) };
            return Ok(Some((mark, sub, color)));
        }
        if let Some(l) = &sym.text {
            let (at, height) = (P2(n(&l.at[0])?, n(&l.at[1])?), n(&l.height)?);
            if height <= 0.0 {
                return Err(said(format!("its text has height {height}; it needs a height above zero")));
            }
            let text = label_text(l, values, &self.parameters, self.samples, self.is_paper()).map_err(said)?;
            return Ok(Some((Mark::Label { at, height, text, align: l.align }, sub, color)));
        }
        let mut pts = Vec::new();
        for [a, b] in &sym.line {
            pts.push(P2(n(a)?, n(b)?));
        }
        if let Some(c) = &sym.arc {
            let (centre, r, from, to) = (P2(n(&c.centre[0])?, n(&c.centre[1])?), n(&c.radius)?, n(&c.from)?, n(&c.to)?);
            if r <= 0.0 || (to - from).abs() > 360.0 || to == from {
                return Err(said(format!(
                    "its arc has radius {r} and runs from {from} to {to} degrees; it needs a radius above zero and up to a full turn"
                )));
            }
            let steps = ((to - from).abs() / ARC_STEP).ceil().max(1.0) as usize;
            pts.extend((0..=steps).map(|k| {
                let (s, c) = (from + (to - from) * k as f64 / steps as f64).to_radians().sin_cos();
                P2(centre.0 + r * c, centre.1 + r * s)
            }));
        }
        pts.extend(sym.curve_points(&mut n).map_err(|e| if e.starts_with("symbol ") { e } else { said(e) })?);
        Ok(Some((Mark::Line { pts, style: sym.style.clone() }, sub, color)))
    }

    /// Its visible forms' solids, sized by `values`, less what their cutters remove; `read`, its formulas as
    /// read already, and `cuts`, what the cutting may still cost.
    fn build<'a>(
        &'a self,
        kernel: &MeshKernel,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
        cuts: &mut csg::Meter,
    ) -> Result<Vec<Piece>, String> {
        Ok(self.build_indexed(kernel, values, read, cuts)?.into_iter().map(|(_, p)| p).collect())
    }

    /// The remaining solids and the positions of their forms, preserving indices when a cut consumes a form.
    fn build_indexed<'a>(
        &'a self,
        kernel: &MeshKernel,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
        cuts: &mut csg::Meter,
    ) -> Result<Vec<(usize, Piece)>, String> {
        if self.has_nested_cutters() {
            return self.host_pieces(values, read, cuts);
        }
        self.build_indexed_with_cutters(kernel, values, read, cuts, &self.repeats(values)?, &[])
    }

    fn build_indexed_with_cutters<'a, K: FormKernel<Solid = Piece, Cutter = kernel::MeshCutter>>(
        &'a self,
        kernel: &K,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
        cuts: &mut csg::Meter,
        repeats: &groups::Repeats,
        nested: &[nested::HostCutter],
    ) -> Result<Vec<(usize, Piece)>, String> {
        let (mut solids, mut voids) = (Vec::new(), Vec::new());
        let explicit: BTreeSet<Guid> = self.forms.iter().flat_map(|f| f.cut_by.iter().chain(&f.joined_by)).copied().collect();
        let mut cutters = HashMap::new();
        let mut indices = HashMap::new();
        let array = |i: usize| repeats.get(&self.forms[i].guid).map(|r| r.array);
        for (i, form) in self.forms.iter().enumerate() {
            let named = explicit.contains(&form.guid);
            if named {
                indices.insert(form.guid, i);
            } else if form.cutting_only {
                continue;
            }
            // An array of no items leaves its forms out: nothing of them stands, or cuts.
            if repeats.get(&form.guid).is_some_and(|r| r.items.is_empty()) {
                continue;
            }
            let built = kernel.form(self, form, values, read).map_err(|e| format!("form {}: {e}", i + 1))?;
            if built.is_empty() {
                continue;
            }
            if !form.void {
                if named {
                    cutters.insert(i, built.iter().map(|solid| kernel.solid_cutter(form, solid)).collect::<Vec<_>>());
                }
                if !form.cutting_only {
                    solids.extend(built.into_iter().map(|solid| (i, solid)));
                }
            } else if form.cuts().forms() {
                voids.push(i);
                cutters.insert(i, built.into_iter().map(|solid| kernel.cutter(form, solid)).collect());
            }
        }
        // What cuts each form: implicit voids first in the original order, honoring any explicit exemptions; then the explicit
        // cutters, by their original body, independent of any cuts applied to it.
        let cutting = |target: usize| -> Vec<usize> {
            let form = &self.forms[target];
            let mut by: Vec<usize> =
                voids.iter().copied().filter(|i| *i > target && !form.uncut_by.contains(&self.forms[*i].guid)).collect();
            let mut used = BTreeSet::new();
            for guid in form.cut_by.iter().chain(&form.joined_by) {
                let Some(i) = indices.get(guid).copied() else { continue };
                if i != target && !(self.forms[i].void && i > target) && used.insert(i) {
                    by.push(i);
                }
            }
            by
        };
        // A form an array repeats is cut once by what is repeated with it, and moved to each item; what isn't repeated with it
        // cuts it where each item stands, and a cutter another array repeats cuts at each of that one's.
        let mut placed = Vec::new();
        let mut moved = HashMap::new();
        let mut tries = 0usize;
        let mut profiles = drill::Profiles::new(self, values, read);
        // Which of its form's solids each is: a form's stand together, in the order it makes them.
        let mut last_target = None;
        let mut nth = 0;
        for (target, mut solid) in solids {
            nth = if last_target.replace(target) == Some(target) { nth + 1 } else { 0 };
            let (mut own, others): (Vec<usize>, Vec<usize>) = cutting(target).into_iter().partition(|i| array(*i) == array(target));
            // The implicit voids repeated with it are holes in its profile where all of them can be, before it is moved: what
            // else cuts it cuts the mesh that makes.
            let implicit = |i: usize| self.forms[i].void && i > target;
            let by = own.iter().filter(|i| implicit(**i));
            let by = by.flat_map(|i| cutters.get(i).into_iter().flatten().map(move |cutter| (*i, cutter)));
            let form_repeats = repeats.get(&self.forms[target].guid);
            let drillable =
                own.iter().any(|i| implicit(*i)) && !nested_reaches_body(&solid, (target, nth), form_repeats, nested, &mut profiles, cuts)?;
            if drillable && kernel.drill(&mut solid, (target, nth), by, &mut profiles) {
                own.retain(|i| !implicit(*i));
            }
            for i in own {
                for cutter in cutters.get(&i).into_iter().flatten() {
                    kernel.cut(&mut solid, cutter, cuts).map_err(|e| format!("form {}: {e}", i + 1))?;
                }
            }
            let mut items = match form_repeats {
                Some(r) => kernel.copies(vec![solid], &r.items).map_err(|e| format!("form {}: {e}", target + 1))?,
                None => vec![solid],
            };
            for i in others {
                let said = |e: String| format!("form {}: {e}", i + 1);
                if let (Some(r), Some(by)) = (repeats.get(&self.forms[i].guid), cutters.get(&i))
                    && !moved.contains_key(&i)
                {
                    moved.insert(i, kernel.moved_cutters(by, &r.items).map_err(said)?);
                }
                let by = moved.get(&i).or_else(|| cutters.get(&i)).map_or(&[][..], Vec::as_slice);
                tries = tries.saturating_add(by.len().saturating_mul(items.len()));
                if tries > groups::MAX_CUTS {
                    return Err(said(format!("the family's arrays would cut forms more than {} times", groups::MAX_CUTS)));
                }
                for solid in &mut items {
                    for cutter in by {
                        kernel.cut(solid, cutter, cuts).map_err(said)?;
                    }
                }
            }
            if !nested.is_empty() {
                let mut profile = nested::HostProfile::new(profiles.region((target, nth)));
                for (i, item) in items.iter_mut().enumerate() {
                    let place = form_repeats.map(|repeat| &repeat.items[i].place);
                    if item.tris.is_empty() {
                        continue;
                    }
                    cuts.spend(item.tris.len() * 3 + nested.len())?;
                    let mut bounds = csg::bounds(&item.tris);
                    for (at, tool) in nested.iter().enumerate() {
                        if csg::bounds_miss(bounds, tool.mesh.bounds) || !profile.reaches(tool, place, cuts)? {
                            continue;
                        }
                        kernel
                            .cut(item, &tool.mesh, cuts)
                            .map_err(|e| self.instance_error(tool.instance, values, format!("form {}: {e}", tool.form + 1)))?;
                        if item.tris.is_empty() {
                            break;
                        }
                        if at + 1 < nested.len() {
                            cuts.spend(item.tris.len() * 3)?;
                            bounds = csg::bounds(&item.tris);
                        }
                    }
                }
            }
            placed.extend(items.into_iter().map(|solid| (target, solid)));
        }
        let solids = placed;
        // Resolve paint against the face keys that survived all cuts.
        let pieces = solids.into_iter().filter_map(|(i, mut piece)| {
            (!piece.tris.is_empty()).then(|| {
                piece.paint = self.paint_of(i, &piece.keys, values);
                (i, piece)
            })
        });
        Ok(pieces.collect())
    }

    /// Form `i`'s own solid, sized by `values`, before any void cuts it: `None` where its `visible`
    /// says it isn't there. `read`, its formulas as read already. A form that makes several solids (by its code, or a sketch of several outlines) is them together,
    /// as one piece of the first one's material.
    pub(crate) fn solid<'a>(
        &'a self,
        i: usize,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Option<Piece>, String> {
        let Some(form) = self.forms.get(i) else { return Ok(None) };
        let mut pieces = MeshKernel.form(self, form, values, read)?.into_iter();
        let Some(mut first) = pieces.next() else { return Ok(None) };
        for p in pieces {
            first.absorb(p);
        }
        Ok(Some(first))
    }

    /// [`Family::solid`] at each item of an array of the form ([`groups`]), `repeats` its arrays' for `values`; as it is drawn
    /// where none repeats it.
    fn solids<'a>(
        &'a self,
        i: usize,
        values: &BTreeMap<String, Val>,
        repeats: &groups::Repeats,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Vec<Piece>, String> {
        let Some(piece) = self.solid(i, values, read)? else { return Ok(Vec::new()) };
        match repeats.get(&self.forms[i].guid) {
            Some(r) => MeshKernel.copies(vec![piece], &r.items),
            None => Ok(vec![piece]),
        }
    }

    /// Form `i`'s solid as its family draws it, sized by `values`: at each item of an array of it, else its own. What a
    /// view picks it by; empty where it builds nothing.
    pub fn form_pieces(&self, i: usize, values: &BTreeMap<String, Val>) -> Vec<Piece> {
        let Ok(repeats) = self.repeats(values) else { return Vec::new() };
        self.solids(i, values, &repeats, &mut HashMap::new()).unwrap_or_default()
    }

    /// Form `form`'s solids, sized by `values`, before any void cuts them: one, or an extrusion's for each region of its sketch, or a form's code's several; none where its
    /// `visible` says it isn't there.
    fn mesh_form<'a>(
        &'a self,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Vec<Piece>, String> {
        let mut num = |e: &'a Expr| number(e, values, read);
        if let Some(v) = &form.visible
            && num(v)? == 0.0
        {
            return Ok(Vec::new());
        }
        self.shape(form, values, read)
    }

    /// [`Family::mesh_form`]'s solids whether its `visible` shows it or not: what a sweep's path follows ([`route`]).
    fn shape<'a>(
        &'a self,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Vec<Piece>, String> {
        let mut num = |e: &'a Expr| number(e, values, read);
        let material = match values.get(&form.material) {
            Some(Val::Text(m)) => m.clone(),
            _ => form.material.clone(),
        };
        if !form.code.is_empty() {
            return self.code_pieces(form, values, material);
        }
        let piece = if !form.mesh.is_empty() {
            mesh(&form.mesh, material)?
        } else if form.kind() != forms::FormKind::Extrusion && form.kind() != forms::FormKind::Revolve {
            let frame = self.frame(&form.host).map_err(|e| format!("its host: {e}"))?;
            let route = if form.routed() { Some(self.route(form, values, read)?) } else { None };
            let given = |u: Option<&profile::ProfileUse>| u.map(|u| self.used_loops(u, values)).transpose();
            let sweep = form.sweep.as_ref();
            let given = [given(sweep.and_then(|s| s.family.as_ref()))?, given(sweep.and_then(|s| s.end_family.as_ref()))?];
            let mut num = |e: &'a Expr| number(e, values, read);
            let (made, plan) = forms::build(form, &frame, route.as_ref(), &mut num, given)?.unwrap_or_default();
            let kernel::Mesh { tris, faces, keys, .. } = made;
            let (bottom, top) = heights(&tris);
            // Seen from above: what a sweep covers along its path; else the hull of what it builds.
            let (outline, holes) =
                plan.unwrap_or_else(|| (crate::geom::hull(tris.iter().flatten().map(|p| P2(p[0], p[1])).collect()), Vec::new()));
            Piece {
                caps: tris.len(),
                tris,
                outline,
                holes,
                bottom,
                top,
                material,
                round: false,
                vis: None,
                nested: Vec::new(),
                faces,
                keys,
                paint: Vec::new(),
                form: crate::ids::Guid::default(),
                path: Vec::new(),
                sub: None,
            }
        } else {
            let (regions, edges) = form.loops_tagged(&mut num)?;
            let (from, to) = (num(&form.from)?, num(&form.to)?);
            if to <= from {
                let unit = if form.revolves() { " degrees" } else { "" };
                return Err(format!("sweeps nothing: from {from} to {to}{unit}"));
            }
            let frame = self.frame(&form.host).map_err(|e| format!("its host: {e}"))?;
            match form.axis_ends() {
                Some([p, q]) => {
                    if to - from > 360.0 {
                        return Err(format!("turns more than all the way round: from {from} to {to} degrees, 360 at most"));
                    }
                    let axis = [P2(num(&p[0])?, num(&p[1])?), P2(num(&q[0])?, num(&q[1])?)];
                    let (made, outline) = revolve(&regions, &edges, axis, (from, to), &frame)?;
                    let kernel::Mesh { tris, faces, keys, .. } = made;
                    let (bottom, top) = heights(&tris);
                    Piece {
                        caps: tris.len(),
                        tris,
                        outline,
                        holes: Vec::new(),
                        bottom,
                        top,
                        material,
                        round: false,
                        vis: None,
                        nested: Vec::new(),
                        faces,
                        keys,
                        paint: Vec::new(),
                        form: crate::ids::Guid::default(),
                        path: Vec::new(),
                        sub: None,
                    }
                }
                None => return self.extruded(form, &regions, &edges, (from, to), &frame, &material),
            }
        };
        let sub = form.subcategory.as_deref().filter(|_| !form.void).and_then(|n| self.subcategory_key(n));
        let mut piece = Piece { vis: form.visibility, form: form.guid, sub, ..piece };
        // It names only the faces it has: a full turn's ends, say, out.
        faces::prune(&mut piece.faces, &mut piece.keys);
        Ok(vec![piece])
    }

    /// The solids an extrusion of `form`'s `regions` makes, from `from` to `to` along `frame`'s normal, `edges` the face each
    /// ring edge sweeps ([`sweep`]): one for each region, so a view from above outlines each where it lies, with nothing
    /// between them. A void's regions are one solid, which cuts as one.
    fn extruded(
        &self,
        form: &Form,
        regions: &[crate::geom::Region],
        edges: &[Vec<FormFace>],
        (from, to): (f64, f64),
        frame: &Frame,
        material: &str,
    ) -> Result<Vec<Piece>, String> {
        let level = frame.z[0].abs() < 1e-12 && frame.z[1].abs() < 1e-12;
        let ring = |ring: &[P2]| -> Vec<P2> { ring.iter().map(|p| frame.point(*p, 0.0)).map(|q| P2(q[0], q[1])).collect() };
        let solids: Vec<&[crate::geom::Region]> = if form.void { vec![regions] } else { regions.chunks(1).collect() };
        let sub = form.subcategory.as_deref().filter(|_| !form.void).and_then(|n| self.subcategory_key(n));
        let mut first = 0;
        let mut out = Vec::with_capacity(solids.len());
        for solid in solids {
            let rings = rings(solid).count();
            let own = edges.get(first..(first + rings).min(edges.len())).unwrap_or_default();
            first += rings;
            let kernel::Mesh { tris, caps, faces, keys } = sweep(solid, own, from, to, frame)?;
            let (bottom, top) = heights(&tris);
            // Seen from above: on a level plane, the profile where it lies, its holes in it; else the hull of what it sweeps.
            let (outline, holes) = match solid {
                [one] if level => {
                    let (mut outline, mut holes) = (ring(&one.outer), one.holes.iter().map(|h| ring(h)).collect::<Vec<_>>());
                    if crate::geom::area(&outline) < 0.0 {
                        outline.reverse();
                        holes.iter_mut().for_each(|h| h.reverse());
                    }
                    (outline, holes)
                }
                _ => (crate::geom::hull(tris.iter().flatten().map(|p| P2(p[0], p[1])).collect()), Vec::new()),
            };
            let mut piece = Piece {
                tris,
                caps,
                outline,
                holes,
                bottom,
                top,
                material: material.to_string(),
                round: form.circle().is_some(),
                vis: form.visibility,
                nested: Vec::new(),
                faces,
                keys,
                paint: Vec::new(),
                form: form.guid,
                path: Vec::new(),
                sub,
            };
            faces::prune(&mut piece.faces, &mut piece.keys);
            out.push(piece);
        }
        Ok(out)
    }

    /// What form `i`'s code makes over `values` (a type's or a component's, worked out), and the material each of its shapes
    /// is of: the one it names (a material parameter's name read as its value), else the form's own.
    pub fn run_code(&self, i: usize, values: &BTreeMap<String, Val>) -> Result<(code::Made, Vec<String>), String> {
        let form = self.forms.get(i).ok_or_else(|| format!("it has no form {}", i + 1))?;
        if form.code.is_empty() {
            return Err(format!("form {} isn't a Model by Code form", i + 1));
        }
        let own = match values.get(&form.material) {
            Some(Val::Text(m)) => m.clone(),
            _ => form.material.clone(),
        };
        self.code_made(form, values, &own)
    }

    /// [`Family::run_code`] of `form`, `own` its material worked out.
    fn code_made(&self, form: &Form, values: &BTreeMap<String, Val>, own: &str) -> Result<(code::Made, Vec<String>), String> {
        let made = code::run(&form.code, code::inputs(&self.parameters, values))?;
        let named = |m: &String| match values.get(m) {
            Some(Val::Text(v)) if self.parameters.iter().any(|p| p.name == *m && p.kind == Kind::Material) => v.clone(),
            _ => m.clone(),
        };
        let materials = made.bodies.iter().map(|b| b.material.as_ref().map(named).unwrap_or_else(|| own.to_string())).collect();
        Ok((made, materials))
    }

    /// What form `form`'s code makes over `values`: each solid a piece of the material it names (a material parameter's name
    /// read as its value), else `material`, the form's; a void's solids joined into one, which cuts as one.
    fn code_pieces(&self, form: &Form, values: &BTreeMap<String, Val>, material: String) -> Result<Vec<Piece>, String> {
        let (made, materials) = self.code_made(form, values, &material)?;
        if made.surfaces && form.void {
            return Err("a void cuts with solids: its code makes surfaces".into());
        }
        let mut bodies: Vec<(Vec<[P3; 3]>, String)> = made.bodies.into_iter().map(|b| b.tris).zip(materials).collect();
        if form.void && bodies.len() > 1 {
            let mut meter = csg::Meter::default();
            let mut all = Vec::new();
            for (tris, _) in bodies.drain(..) {
                all = if all.is_empty() { tris } else { csg::union(&all, &tris, &mut meter)? };
            }
            bodies = vec![(all, material)];
        }
        let sub = form.subcategory.as_deref().filter(|_| !form.void).and_then(|n| self.subcategory_key(n));
        bodies
            .into_iter()
            .map(|(tris, m)| {
                let piece = mesh(&tris, m)?;
                let (outline, holes) = silhouette::outline(&tris);
                Ok(Piece { vis: form.visibility, form: form.guid, sub, outline, holes, ..piece })
            })
            .collect()
    }

    /// Where each of its forms lies, sized by `values`, before any void cuts it: its place in
    /// `forms`, whether it is a void, and the box its solid fills in the family's own axes. A form
    /// that builds to nothing on its own — a formula it can't read, a profile with no area — is left
    /// out: what a warning tells is best worked out around it, not stopped by it.
    pub fn shapes(&self, values: &BTreeMap<String, Val>) -> Vec<Shape> {
        let Ok(f) = self.flexed(values) else { return Vec::new() };
        let mut read = HashMap::new();
        let mut out = Vec::new();
        let Ok(repeats) = f.repeats(values) else { return Vec::new() };
        for i in 0..f.forms.len() {
            for piece in f.solids(i, values, &repeats, &mut read).unwrap_or_default() {
                out.extend(Shape::of(i, f.forms[i].void, &piece.tris));
            }
        }
        out
    }

    /// The voids a door's or a window's family cuts its wall with, sized by `values`, in its own axes: each void that reaches
    /// across into the wall (its `Wall Thickness` about the family's insertion point in y) and cuts the host ([`Cuts::host`]: unless it says `forms`),
    /// whatever its place in the list, as Revit's do (F10d; before, only a void that cut none of the forms listed before it
    /// did). They are the opening's shape in the wall, in place of the rectangle of its `Width` and `Height`; none, of another
    /// category, or of a family with none, and the rectangle stands. A void that cuts the forms alone (a sash's light) cuts
    /// them and leaves the wall to the rest.
    pub fn host_voids(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Vec<[P3; 3]>>, String> {
        if !self.category.hosted() || !self.forms.iter().any(|f| f.void && f.cuts().host()) {
            return Ok(Vec::new());
        }
        // Across the wall it stands in: one that doesn't reach the wall cuts nothing, and leaves the rectangle.
        let (origin_y, wall) = (self.origin()[1], wall_of(values));
        let f = self.flexed(values).map_err(|e| e.to_string())?;
        let mut read = HashMap::new();
        let mut out = Vec::new();
        let repeats = f.repeats(values)?;
        for i in (0..f.forms.len()).filter(|i| f.forms[*i].void && f.forms[*i].cuts().host()) {
            for piece in f.solids(i, values, &repeats, &mut read).map_err(|e| format!("form {}: {e}", i + 1))? {
                if Shape::of(i, true, &piece.tris).is_some_and(|s| s.reaches_wall(origin_y, wall)) {
                    out.push(piece.tris);
                }
            }
        }
        Ok(out)
    }

    /// The area, mm², its host-cutting voids take from its host: each straight extrusion's volume over its sweep, as its
    /// profile measures. None for a family with no such void, or one whose void isn't a straight extrusion.
    pub fn host_void_area(&self, values: &BTreeMap<String, Val>) -> Option<f64> {
        let f = self.flexed(values).ok()?;
        let mut read = HashMap::new();
        let repeats = f.repeats(values).ok()?;
        let mut area = 0.0;
        let mut any = false;
        for i in 0..f.forms.len() {
            let form = &f.forms[i];
            if !form.void || !form.cuts().host() {
                continue;
            }
            if form.kind() != forms::FormKind::Extrusion {
                return None;
            }
            let from = number(&form.from, values, &mut read).ok()?;
            let to = number(&form.to, values, &mut read).ok()?;
            let length = to - from;
            if !length.is_finite() || length <= 0.0 {
                return None;
            }
            let Some(piece) = f.solid(i, values, &mut read).ok()? else { continue };
            let items = groups::items_of(&repeats, form.guid).len();
            if items == 0 {
                continue;
            }
            let volume = items as f64 * piece.tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c))).sum::<f64>() / 6.0;
            area += volume.abs() / length;
            any = true;
        }
        any.then_some(area)
    }

    /// The voids a door's or a window's family cut its wall with before a void had `cuts` (F10d), by `values`: each that
    /// reaches into the wall and cuts none of the solid forms listed before it, by their boxes. The forms' places in its
    /// list, for [`Family::pin_cuts`].
    fn voids_before_cuts(&self, values: &BTreeMap<String, Val>) -> Result<Vec<usize>, String> {
        let (origin_y, wall) = (self.origin()[1], wall_of(values));
        let f = self.flexed(values).map_err(|e| e.to_string())?;
        let mut read = HashMap::new();
        let (mut solids, mut out): (Vec<Shape>, Vec<usize>) = (Vec::new(), Vec::new());
        for i in 0..f.forms.len() {
            let Some(piece) = f.solid(i, values, &mut read).map_err(|e| format!("form {}: {e}", i + 1))? else {
                continue;
            };
            let Some(shape) = Shape::of(i, f.forms[i].void, &piece.tris) else { continue };
            if !shape.void {
                solids.push(shape);
            } else if !solids.iter().any(|solid| shape.over(solid)) && shape.reaches_wall(origin_y, wall) {
                out.push(i);
            }
        }
        Ok(out)
    }

    /// FORMAT 17 to 18 (F10d), a door's or a window's family: each void that the old rule didn't cut the wall with, though
    /// it reaches into it (it cut a solid form listed before it, by their boxes, in any of the family's types), now says
    /// `forms`, so it cuts what it did and nothing more; one that did cut the wall cut none of the forms, and reads as it did.
    /// The union over the types is a limit: the old rule decided type by type, and one `cuts` is the void's for all of them,
    /// so a type whose void was clear of the solids (another type's, or another default of an instance parameter, overlapping)
    /// no longer cuts the wall. It keeps the opening's rectangle there, as 17, which had no such rule, drew it.
    pub(crate) fn pin_cuts(&mut self) {
        for n in &mut self.nested {
            n.family.pin_cuts();
        }
        if !self.category.hosted() || !self.forms.iter().any(|f| f.void && f.cuts.is_none()) {
            return;
        }
        let sets: Vec<BTreeMap<String, Val>> = self.types.keys().filter_map(|t| self.values(t, &BTreeMap::new()).ok()).collect();
        let wall_of_type = |values: &BTreeMap<String, Val>| {
            let (origin_y, wall) = (self.origin()[1], wall_of(values));
            let f = self.flexed(values).ok()?;
            let mut read = HashMap::new();
            let reach: Vec<usize> = (0..f.forms.len())
                .filter(|i| f.forms[*i].void)
                .filter(|i| {
                    f.solid(*i, values, &mut read)
                        .ok()
                        .flatten()
                        .and_then(|p| Shape::of(*i, true, &p.tris))
                        .is_some_and(|s| s.reaches_wall(origin_y, wall))
                })
                .collect();
            Some((reach, self.voids_before_cuts(values).ok()?))
        };
        let mut pinned: BTreeSet<usize> = BTreeSet::new();
        for values in &sets {
            if let Some((reach, took)) = wall_of_type(values) {
                pinned.extend(reach.into_iter().filter(|i| !took.contains(i)));
            }
        }
        for i in pinned {
            if let Some(form) = self.forms.get_mut(i).filter(|f| f.cuts.is_none()) {
                form.cuts = Some(Cuts::Forms);
            }
        }
    }

    /// The voids a component of it placed on a face cuts its host with (Place on Face), sized by `values`, in its own axes:
    /// each void that cuts the host ([`Cuts::host`]: `both` or `host`), whatever its place in the list, as a door's cuts its
    /// wall ([`Family::host_voids`], F10d); never one that cuts the forms alone. Whether one reaches its host is for where it
    /// stands to say: one that doesn't cuts nothing. Revit's face-based families always cut their host with such voids,
    /// whatever `cut_with_voids_when_loaded` says (that permission applies to explicit project cuts). Before, a `both` void listed after
    /// a solid it overlapped, by their boxes, cut the face no more: a face-hosted component came only with 19, so no file
    /// holds one placed by that rule, and none needs a step.
    pub fn face_voids(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Vec<[P3; 3]>>, String> {
        if self.adaptive.is_some() || !self.forms.iter().any(|f| f.void && f.cuts().host()) {
            return Ok(Vec::new());
        }
        let f = self.flexed(values).map_err(|e| e.to_string())?;
        let mut read = HashMap::new();
        let mut out = Vec::new();
        let repeats = f.repeats(values)?;
        for i in (0..f.forms.len()).filter(|i| f.forms[*i].void && f.forms[*i].cuts().host()) {
            for piece in f.solids(i, values, &repeats, &mut read).map_err(|e| format!("form {}: {e}", i + 1))? {
                if Shape::of(i, true, &piece.tris).is_some() {
                    out.push(piece.tris);
                }
            }
        }
        Ok(out)
    }

    /// What's wrong with it, which a change may not go ahead with, and what's worth knowing, which
    /// doesn't stop it: every finding, not only the first, so they're fixed in one go.
    pub fn problems(&self, has_material: &dyn Fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
        validate::problems(self, has_material)
    }

    /// Each name its formulas say that isn't one of its parameters, a line each: what a command changing it refuses
    /// ([`Family::problems`]) and what opening a file that holds it warns of.
    pub fn unknown_names(&self) -> Vec<String> {
        validate::unknown_said(self)
    }
}

/// `e` as a number: itself, or its formula worked out over `values`; `read`, the formulas as read already.
/// The names between braces in a label's `value`: `{Circuit}` reads the parameter `Circuit`.
/// The parameters a label's value names in `{...}`, in the order it reads them; why it isn't a label's value, if it isn't.
pub fn label_parameters(value: &str) -> Result<Vec<&str>, String> {
    fields(value)
}

fn fields(value: &str) -> Result<Vec<&str>, String> {
    let (mut out, mut rest) = (Vec::new(), value);
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            return Err("its text has a `{` with no `}` to close it".into());
        };
        out.push(rest[open + 1..open + close].trim());
        rest = &rest[open + close + 1..];
    }
    Ok(out)
}

/// A label's `value` with each `{Parameter}` replaced by that parameter's value: a number as plainly as it reads (3, 2.5), an
/// area in m² and a volume in m³, words (a material's name, text) as they are.
fn said_text(value: &str, values: &BTreeMap<String, Val>, parameters: &[Parameter]) -> Result<String, String> {
    said_text_in(value, values, parameters, true, false)
}

/// [`said_text`], a name the family hasn't left in braces: an editor draws a label while it is being typed, and the family's
/// check is what refuses it on load.
pub(super) fn said_text_or_placeholder(value: &str, values: &BTreeMap<String, Val>, parameters: &[Parameter]) -> Result<String, String> {
    said_text_in(value, values, parameters, false, true)
}

/// What a label's `{name}` reads before the parameter itself, where its values hold it: words for it, a power with its unit, while
/// formulas go on reading the number. No parameter's name holds a brace.
pub(crate) fn said_as(name: &str) -> String {
    format!("{{{name}}}")
}

fn said_text_in(
    value: &str,
    values: &BTreeMap<String, Val>,
    parameters: &[Parameter],
    filled: bool,
    placeholder: bool,
) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = value;
    for name in fields(value)? {
        let Some(open) = rest.find('{') else { break };
        out.push_str(&rest[..open]);
        let close = rest[open..].find('}').unwrap_or(0) + open;
        rest = &rest[close + 1..];
        match values.get(&said_as(name)).or_else(|| values.get(name)) {
            Some(Val::Number(x)) => {
                // An area or a volume in m² or m³ and a power in kW, whatever the project's units: a family has none of its own.
                let x = match parameters.iter().find(|p| p.name == name).map(|p| p.kind) {
                    Some(Kind::Area) => x / 1e6,
                    Some(Kind::Volume) => x / 1e9,
                    Some(Kind::Power) => x / 1e3,
                    _ => *x,
                };
                let plain = format!("{x:.3}");
                out.push_str(plain.trim_end_matches('0').trim_end_matches('.'));
            }
            Some(Val::Text(t)) => out.push_str(t),
            Some(Val::Currency(n)) => out.push_str(&n.to_string()),
            Some(Val::Empty) => {}
            Some(v @ Val::Choice { .. }) => out.push_str(&said_choice(v)),
            None if placeholder => out.push_str(&format!("{{{name}}}")),
            None => return Err(format!("its text reads `{{{name}}}`, which isn't one of the family's parameters")),
        }
        if out.chars().count() > MAX_TEXT {
            break;
        }
    }
    out.push_str(rest);
    if filled && out.trim().is_empty() {
        return Err("its text is empty; give it a `value` with something to letter".into());
    }
    if out.chars().count() > MAX_TEXT {
        return Err(format!("its text is longer than {MAX_TEXT} characters"));
    }
    Ok(out)
}

/// `text` in our lettering, capitals `height` tall, `at` the middle of its line vertically and, as `align` says, its start,
/// middle or end (y up), as polylines.
pub fn lettering(text: &str, at: P2, height: f64, align: Align) -> Vec<Vec<P2>> {
    let h = height as f32;
    let width = f64::from(font::width(text, h));
    let left = at.0
        - match align {
            Align::Left => 0.0,
            Align::Center => width / 2.0,
            Align::Right => width,
        };
    font::strokes(text, 0.0, 0.0, h)
        .into_iter()
        .map(|line| line.into_iter().map(|(x, y)| P2(left + f64::from(x), at.1 - height / 2.0 - f64::from(y))).collect())
        .collect()
}

/// What `e` is worth for `values`: a number, or a formula worked out.
pub fn worth(e: &Expr, values: &BTreeMap<String, Val>) -> Result<f64, String> {
    number(e, values, &mut HashMap::new())
}

pub(crate) fn number<'a>(
    e: &'a Expr,
    values: &BTreeMap<String, Val>,
    read: &mut HashMap<&'a str, Result<Node, String>>,
) -> Result<f64, String> {
    let x = match e {
        Expr::Number(x) => *x,
        Expr::Formula(f) => match read.entry(f.as_str()).or_insert_with(|| parse(f)) {
            Ok(node) => worked(f, node, &mut |n: &str| match values.get(n) {
                Some(Val::Number(x)) => Ok(*x),
                Some(Val::Currency(n)) => Ok(n.number()),
                Some(Val::Empty | Val::Text(_)) => Err(format!("`{n}` is words (a material, text, a URL), not a number")),
                Some(Val::Choice { .. }) => Err(format!("`{n}` is a family type, not a number")),
                None => Err(format!("`{n}` isn't one of its parameters")),
            })?,
            Err(e) => return Err(e.clone()),
        },
    };
    if x.is_finite() && x.abs() <= MAX_COORD { Ok(x) } else { Err(format!("{x} is not a usable number")) }
}

/// Three numbers or formulas, worked out.
fn point<'a>(
    v: &'a [Expr; 3],
    values: &BTreeMap<String, Val>,
    read: &mut HashMap<&'a str, Result<Node, String>>,
) -> Result<[f64; 3], String> {
    Ok([number(&v[0], values, read)?, number(&v[1], values, read)?, number(&v[2], values, read)?])
}

/// How low and how high `tris` reach.
fn heights(tris: &[[P3; 3]]) -> (f64, f64) {
    tris.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])))
}

/// The triangles that cap a profile `ring`, counter-clockwise; or why it can't be capped: it crosses itself.
fn cap(ring: &[P2]) -> Result<Vec<[usize; 3]>, String> {
    let pt = |i: usize| ring.get(i).copied().unwrap_or_default();
    let caps = crate::geom::triangulate(ring);
    let covered: f64 = caps.iter().map(|[a, b, c]| (pt(*b) - pt(*a)).cross(pt(*c) - pt(*a)) / 2.0).sum();
    let area = crate::geom::area(ring);
    if (covered - area).abs() > 1e-6 * area + 1e-3 {
        return Err("its profile crosses itself".into());
    }
    Ok(caps)
}

/// A loop's cap: its corners, and its triangles as three of them each.
type Capped = (Vec<P2>, Vec<[usize; 3]>);

/// The triangles that cap each loop of a profile, counter-clockwise, with the corners they index: a loop without holes as
/// [`cap`] caps it (as a profile from before sketches was), one with holes by the constrained triangulation, round them.
fn caps(regions: &[crate::geom::Region]) -> Result<Vec<Capped>, String> {
    regions
        .iter()
        .map(|r| {
            if r.holes.is_empty() {
                Ok((r.outer.clone(), cap(&r.outer)?))
            } else {
                let t = crate::triangulation::constrained(&r.outer, &r.holes, &[], &[])
                    .map_err(|e| format!("its profile can't be capped: {e}"))?;
                Ok((t.points, t.triangles))
            }
        })
        .collect()
}

/// Every ring of `regions`: each outline (counter-clockwise), then its holes (clockwise).
fn rings(regions: &[crate::geom::Region]) -> impl Iterator<Item = &Vec<P2>> {
    regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
}

/// `regions`, each outline counter-clockwise and its holes clockwise in `frame`'s plane, swept along its normal from `from`
/// to `to`: their caps, then their sides, every triangle turned out; and how many the caps take. Each triangle is tagged: the caps [`FormFace::Start`] (at `from`) and [`FormFace::End`], a side its ring edge's key in `edges` (each
/// ring's, as [`rings`] walks them; one it lacks, [`FormFace::All`]).
pub(crate) fn sweep(
    regions: &[crate::geom::Region],
    edges: &[Vec<FormFace>],
    from: f64,
    to: f64,
    frame: &Frame,
) -> Result<kernel::Mesh, String> {
    // A normal that points down the family's axis it lies most along (Center (Front/Back)'s, -y) is swept the axis' own way,
    // in the frame mirrored: the same solid, its triangles as they were when such a form named `xz`.
    let k = (1..3).fold(0, |k, i| if frame.z[i].abs() > frame.z[k].abs() { i } else { k });
    let flipped = frame.z[k] < 0.0;
    let (frame, from, to) = if flipped { (Frame { z: frame.z.map(|x| -x), ..*frame }, -to, -from) } else { (*frame, from, to) };
    let at = |p: P2, t: f64| frame.point(p, t);
    let capped = caps(regions)?;
    let mut table = faces::Table::default();
    // Mirrored, the cap at `to` here is the form's `from`.
    let (top, bottom) = if flipped { (FormFace::Start, FormFace::End) } else { (FormFace::End, FormFace::Start) };
    let (top, bottom) = (table.id(top), table.id(bottom));
    let mut tris = Vec::new();
    let mut tags = Vec::new();
    for (points, caps) in &capped {
        let pt = |i: usize| points.get(i).copied().unwrap_or_default();
        for &[a, b, c] in caps {
            tris.push([at(pt(a), to), at(pt(b), to), at(pt(c), to)]);
            tris.push([at(pt(a), from), at(pt(c), from), at(pt(b), from)]);
            tags.extend([top, bottom]);
        }
    }
    let count = tris.len();
    let ids = table.edges(edges, rings(regions).map(Vec::len));
    for (ring, ids) in rings(regions).zip(&ids) {
        for ((a, b), id) in crate::geom::ring_edges(ring).zip(ids) {
            let (a0, b0, a1, b1) = (at(a, from), at(b, from), at(a, to), at(b, to));
            tris.push([a0, b0, b1]);
            tris.push([a0, b1, a1]);
            tags.extend([*id, *id]);
        }
    }
    // A mirrored frame (its normal not x × y) turns its triangles the other way to face out.
    if !frame.right_handed() {
        tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Ok(kernel::Mesh { tris, caps: count, faces: tags, keys: table.keys })
}

/// `regions`, each outline counter-clockwise and its holes clockwise in `frame`'s plane, turned about the line through
/// `axis` (in that plane) from `from` to `to` degrees, right-handed from the axis' first point toward its second: its
/// triangles, every one turned out, a full turn's sides only and a part-turn's with its two ends capped; and its outline
/// seen from above.
///
/// Each triangle is tagged: a part-turn's end at `from` [`FormFace::Start`], at `to` [`FormFace::End`], a side its
/// ring edge's key in `edges`, as [`sweep`]'s.
fn revolve(
    regions: &[crate::geom::Region],
    edges: &[Vec<FormFace>],
    [p0, p1]: [P2; 2],
    (from, to): (f64, f64),
    frame: &Frame,
) -> Result<(kernel::Mesh, Vec<P2>), String> {
    if p0.dist(p1) < 1e-6 {
        return Err("its axis starts and ends at one point: it needs a direction".into());
    }
    let capped = caps(regions)?;
    // Each corner's distance along the axis, and out from it to its left (none, on it).
    let (along, left) = ((p1 - p0).unit(), (p1 - p0).unit().perp());
    let reach_of = |c: P2| {
        let (t, r) = ((c - p0).dot(along), (c - p0).dot(left));
        (t, if r.abs() < 1e-6 { 0.0 } else { r })
    };
    let reach: Vec<(f64, f64)> = rings(regions).flatten().map(|c| reach_of(*c)).collect();
    let (least, most) = reach.iter().fold((0.0_f64, 0.0_f64), |(lo, hi), (_, r)| (lo.min(*r), hi.max(*r)));
    if least < 0.0 && most > 0.0 {
        return Err("its profile crosses its axis: draw it to one side of it".into());
    }
    if least == 0.0 && most == 0.0 {
        return Err("its profile lies along its axis: it needs some width off it".into());
    }
    // In 3D: along the axis (`u`), out from it (`n`), and the way a corner out to its left turns (`w`). One out to
    // the right turns the other way, which turns its triangles inside out.
    let (o, u, n) = (frame.point(p0, 0.0), frame.dir(along), frame.dir(left));
    let w = cross(u, n);
    let turn = to - from;
    let full = turn > 360.0 - 1e-9;
    let steps = fineness::steps(turn, most.max(-least));
    let angle = |k: usize| (from + turn * (if full { k % steps } else { k }) as f64 / steps as f64).to_radians().sin_cos();
    let at = |c: P2, k: usize| -> P3 {
        let (t, r) = reach_of(c);
        let (s, c) = angle(k);
        add(add(o, mul(u, t)), mul(add(mul(n, c), mul(w, s)), r)).map(|x| (x * 1e9).round() / 1e9 + 0.0)
    };
    let mut tris = Vec::new();
    let mut tags = Vec::new();
    let mut table = faces::Table::default();
    let (start, end) = (table.id(FormFace::Start), table.id(FormFace::End));
    let ids = table.edges(edges, rings(regions).map(Vec::len));
    let mut push = |t: [P3; 3], tag: u32| {
        // A corner on the axis stays put as it turns, which leaves a side with no area.
        if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
            tris.push(if least < 0.0 { [t[0], t[2], t[1]] } else { t });
            tags.push(tag);
        }
    };
    if !full {
        for (points, caps) in &capped {
            let pt = |i: usize| points.get(i).copied().unwrap_or_default();
            for &[a, b, c] in caps {
                push([at(pt(a), steps), at(pt(b), steps), at(pt(c), steps)], end);
                push([at(pt(a), 0), at(pt(c), 0), at(pt(b), 0)], start);
            }
        }
    }
    for (ring, ids) in rings(regions).zip(&ids) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let id = match ids.get(i) {
                Some(id) => *id,
                None => table.all(),
            };
            for k in 0..steps {
                let (a0, b0, a1, b1) = (at(a, k), at(b, k), at(a, k + 1), at(b, k + 1));
                push([a0, b0, b1], id);
                push([a0, b1, a1], id);
            }
        }
    }
    // Seen from above, a part-turn about an upright axis is a slice of a ring from the profile's widest to its
    // narrowest; any other, the hull of what it comes to. ponytail: the hull stands for the outline of the rest.
    let outline = if u[0].abs() < 1e-9 && u[1].abs() < 1e-9 && !full {
        let inner = reach.iter().map(|(_, r)| r.abs()).fold(f64::INFINITY, f64::min);
        // A profile to the axis' right is out along minus `n`.
        let side = if least < 0.0 { -1.0 } else { 1.0 };
        let arc = |r: f64, k: usize| {
            let (s, c) = angle(k);
            P2(o[0] + side * r * (n[0] * c + w[0] * s), o[1] + side * r * (n[1] * c + w[1] * s))
        };
        let mut pts: Vec<P2> = (0..=steps).map(|k| arc(most.max(-least), k)).collect();
        if inner > 0.0 {
            pts.extend((0..=steps).rev().map(|k| arc(inner, k)));
        } else {
            pts.push(P2(o[0], o[1]));
        }
        if crate::geom::area(&pts) < 0.0 {
            pts.reverse();
        }
        pts
    } else {
        crate::geom::hull(tris.iter().flatten().map(|p| P2(p[0], p[1])).collect())
    };
    let caps = tris.len();
    Ok((kernel::Mesh { tris, caps, faces: tags, keys: table.keys }, outline))
}

/// A form a file brought as triangles: its outline seen from above, the hull round them.
fn mesh(tris: &[[P3; 3]], material: String) -> Result<Piece, String> {
    if tris.len() > MAX_TRIANGLES {
        return Err(format!("it has more than {MAX_TRIANGLES} triangles"));
    }
    if tris.iter().flatten().flatten().any(|x| !x.is_finite() || x.abs() > MAX_COORD) {
        return Err("a corner of it isn't a usable number".into());
    }
    let (bottom, top) = tris.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
    // ponytail: the convex hull stands for its outline; trace its silhouette if hulls mislead.
    let outline = crate::geom::hull(tris.iter().flatten().map(|p| P2(p[0], p[1])).collect());
    Ok(Piece {
        tris: tris.to_vec(),
        caps: tris.len(),
        outline,
        holes: Vec::new(),
        bottom,
        top,
        material,
        round: false,
        vis: None,
        nested: Vec::new(),
        faces: vec![0; tris.len()],
        keys: vec![FormFace::All],
        paint: Vec::new(),
        form: crate::ids::Guid::default(),
        path: Vec::new(),
        sub: None,
    })
}

/// The families a new project starts with, BIMCraft's own: tables, chairs, beds, sofas, desks,
/// wardrobes, base cabinets, WCs, washbasins and bathtubs, named in `language`, their formulas in
/// its words. A table or a chair stands on its centre, its back (a chair's) to its +y; the rest
/// stand with their backs on their x axis, their fronts toward -y, so they go against a wall.
pub fn library(language: crate::language::Language) -> BTreeMap<String, Family> {
    use serde_json::json;
    let w = |s: &str| language.word(s).to_string();
    let (width, depth, height, length) = (w("Width"), w(msg!("Depth")), w("Height"), w(msg!("Length")));
    let (thick, leg, seat, mat) = (w(msg!("Thickness")), w(msg!("Leg Width")), w(msg!("Seat Height")), w("Material"));
    let (timber, fabric, porcelain, concrete) = (w(msg!("Timber")), w(msg!("Fabric")), w(msg!("Porcelain")), w(msg!("Concrete")));
    // A box: x from `x0` to `x1`, y from `y0` to `y1`, up from `z0` to `z1`, of `m`.
    let block = |[x0, y0, x1, y1]: [Value; 4], z0: Value, z1: Value, m: &str| json!({"profile": [[x0, y0], [x1.clone(), y0], [x1, y1.clone()], [x0, y1]], "from": z0, "to": z1, "material": m});
    let f = |e: String| Value::String(e);
    let n = |x: f64| json!(x);
    let size = |name: &str, value: f64| json!({"name": name, "value": value});
    let material = |name: &str, value: &str| json!({"name": name, "kind": "material", "value": value});
    let (half_w, half_l) = (format!("{width} / 2"), format!("{length} / 2"));
    let neg = |e: &str| f(format!("-({e})"));
    let mut families = Vec::new();
    // Four legs at the corners of a top `w` by `d`, 50 in from its edges, up to `z`.
    let legs = |w: &str, d: &str, z: &str| -> Vec<Value> {
        [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .map(|(east, north)| {
                let x = if east {
                    [f(format!("({w}) / 2 - 50 - {leg}")), f(format!("({w}) / 2 - 50"))]
                } else {
                    [f(format!("-({w}) / 2 + 50")), f(format!("-({w}) / 2 + 50 + {leg}"))]
                };
                let y = if north {
                    [f(format!("({d}) / 2 - 50 - {leg}")), f(format!("({d}) / 2 - 50"))]
                } else {
                    [f(format!("-({d}) / 2 + 50")), f(format!("-({d}) / 2 + 50 + {leg}"))]
                };
                let [x0, x1] = x;
                let [y0, y1] = y;
                block([x0, y0, x1, y1], n(0.0), f(z.to_string()), &mat)
            })
            .collect()
    };
    let top = format!("{height} - {thick}");
    let mut forms = vec![block(
        [neg(&half_w), f(format!("-{depth} / 2")), f(half_w.clone()), f(format!("{depth} / 2"))],
        f(top.clone()),
        f(height.clone()),
        &mat,
    )];
    forms.extend(legs(&width, &depth, &top));
    families.push((
        w(msg!("Table")),
        json!({
            "parameters": [size(&width, 1600.0), size(&depth, 900.0), size(&height, 750.0), size(&thick, 40.0), size(&leg, 60.0), material(&mat, &timber)],
            "types": {"1600 x 900": {}, "1200 x 800": {&width: 1200, &depth: 800}, "2000 x 1000": {&width: 2000, &depth: 1000}},
            "forms": forms
        }),
    ));
    // A chair: its seat, its back over the seat's rear edge, and its legs.
    let under = format!("{seat} - {thick}");
    let mut forms = vec![
        block(
            [neg(&half_w), f(format!("-{depth} / 2")), f(half_w.clone()), f(format!("{depth} / 2"))],
            f(under.clone()),
            f(seat.clone()),
            &mat,
        ),
        json!({"plane": "xz", "profile": [[neg(&half_w), seat], [half_w, seat], [half_w, height], [neg(&half_w), height]],
               "from": format!("{depth} / 2 - {thick}"), "to": format!("{depth} / 2"), "material": mat}),
    ];
    forms.extend(legs(&format!("{width} + 100"), &format!("{depth} + 100"), &under));
    families.push((
        w(msg!("Chair")),
        json!({
            "parameters": [size(&width, 450.0), size(&depth, 450.0), size(&seat, 450.0), size(&height, 850.0), size(&thick, 40.0), size(&leg, 40.0), material(&mat, &timber)],
            "types": {"450 x 450": {}},
            "forms": forms
        }),
    ));
    // A bed against a wall: its base, its mattress, its headboard, and a pillow, two on a double.
    let head = w(msg!("Headboard Height"));
    let pillow = |x0: String, x1: String, shown: &str| {
        let mut b = block([f(x0), n(-500.0), f(x1), n(-100.0)], f(height.clone()), f(format!("{height} + 120")), &fabric);
        b["visible"] = json!(shown);
        b
    };
    families.push((
        w(msg!("Bed")),
        json!({
            "parameters": [size(&width, 1600.0), size(&length, 2000.0), size(&height, 450.0), size(&head, 900.0), material(&mat, &timber)],
            "types": {"1600 x 2000": {}, "900 x 2000": {&width: 900}, "1800 x 2000": {&width: 1800}},
            "forms": [
                block([neg(&half_w), neg(&length), f(half_w.clone()), n(0.0)], n(0.0), n(300.0), &mat),
                block([f(format!("-({width}) / 2 + 20")), f(format!("-({length}) + 20")), f(format!("{width} / 2 - 20")), n(-60.0)], n(300.0), f(height.clone()), &fabric),
                {"plane": "xz", "profile": [[neg(&half_w), 0], [half_w, 0], [half_w, head], [neg(&half_w), head]], "from": -60, "to": 0, "material": mat},
                pillow(format!("-({width}) / 2 + 80"), "-40".into(), &format!("{width} > 1200")),
                pillow("40".into(), format!("{width} / 2 - 80"), &format!("{width} > 1200")),
                pillow(format!("-({width}) / 2 + 80"), format!("{width} / 2 - 80"), &format!("{width} <= 1200"))
            ]
        }),
    ));
    // A sofa: its seat between its arms, its back.
    let arm = w(msg!("Arm Width"));
    families.push((
        w(msg!("Sofa")),
        json!({
            "parameters": [size(&width, 2000.0), size(&depth, 900.0), size(&seat, 420.0), size(&height, 800.0), size(&arm, 180.0), material(&mat, &fabric)],
            "types": {"2000 x 900": {}, "1600 x 900": {&width: 1600}},
            "forms": [
                block([f(format!("-({width}) / 2 + {arm}")), neg(&depth), f(format!("{width} / 2 - {arm}")), n(-200.0)], n(0.0), f(seat.clone()), &mat),
                block([neg(&half_w), n(-200.0), f(half_w.clone()), n(0.0)], n(0.0), f(height.clone()), &mat),
                block([neg(&half_w), neg(&depth), f(format!("-({width}) / 2 + {arm}")), n(-200.0)], n(0.0), n(600.0), &mat),
                block([f(format!("{width} / 2 - {arm}")), neg(&depth), f(half_w.clone()), n(-200.0)], n(0.0), n(600.0), &mat)
            ]
        }),
    ));
    // A desk: its top on two side panels, a modesty panel between them.
    families.push((
        w(msg!("Desk")),
        json!({
            "parameters": [size(&width, 1400.0), size(&depth, 700.0), size(&height, 740.0), size(&thick, 30.0), material(&mat, &timber)],
            "types": {"1400 x 700": {}, "1200 x 600": {&width: 1200, &depth: 600}},
            "forms": [
                block([neg(&half_w), neg(&depth), f(half_w.clone()), n(0.0)], f(top.clone()), f(height.clone()), &mat),
                block([neg(&half_w), f(format!("-({depth}) + 20")), f(format!("-({width}) / 2 + 25")), n(-20.0)], n(0.0), f(top.clone()), &mat),
                block([f(format!("{width} / 2 - 25")), f(format!("-({depth}) + 20")), f(half_w.clone()), n(-20.0)], n(0.0), f(top.clone()), &mat),
                block([f(format!("-({width}) / 2 + 25")), n(-60.0), f(format!("{width} / 2 - 25")), n(-40.0)], n(300.0), f(top.clone()), &mat)
            ]
        }),
    ));
    // A wardrobe on its plinth.
    families.push((
        w(msg!("Wardrobe")),
        json!({
            "category": "casework",
            "parameters": [size(&width, 1200.0), size(&depth, 600.0), size(&height, 2100.0), material(&mat, &timber)],
            "types": {"1200 x 600": {}, "900 x 600": {&width: 900}},
            "forms": [
                block([neg(&half_w), neg(&depth), f(half_w.clone()), n(0.0)], n(80.0), f(height.clone()), &mat),
                block([f(format!("-({width}) / 2 + 50")), f(format!("-({depth}) + 50")), f(format!("{width} / 2 - 50")), n(0.0)], n(0.0), n(80.0), &mat)
            ]
        }),
    ));
    // A base cabinet: its plinth, set back for toes; its carcass; its worktop over the front.
    let worktop = w(msg!("Worktop"));
    families.push((
        w(msg!("Base Cabinet")),
        json!({
            "category": "casework",
            "parameters": [size(&width, 1800.0), size(&depth, 600.0), size(&height, 900.0), material(&mat, &timber), material(&worktop, &concrete)],
            "types": {"1800 x 600": {}, "1200 x 600": {&width: 1200}, "600 x 600": {&width: 600}},
            "forms": [
                block([neg(&half_w), f(format!("-({depth}) + 60")), f(half_w.clone()), n(0.0)], n(0.0), n(100.0), &mat),
                block([neg(&half_w), f(format!("-({depth}) + 20")), f(half_w.clone()), n(0.0)], n(100.0), f(format!("{height} - 40")), &mat),
                block([neg(&half_w), neg(&depth), f(half_w.clone()), n(0.0)], f(format!("{height} - 40")), f(height.clone()), &worktop)
            ]
        }),
    ));
    // A WC: its cistern against the wall, its bowl.
    families.push((
        w(msg!("WC")),
        json!({
            "category": "plumbing",
            "kind": "wc",
            "types": {"400 x 650": {}},
            "forms": [
                block([n(-200.0), n(-180.0), n(200.0), n(0.0)], n(380.0), n(800.0), &porcelain),
                block([n(-160.0), n(-380.0), n(160.0), n(-150.0)], n(0.0), n(400.0), &porcelain),
                {"circle": {"centre": [0, -470], "radius": 180}, "from": 0, "to": 400, "material": porcelain}
            ],
            // Its waste through the floor under the bowl, and the cistern's cold water in the wall.
            "connectors": [
                crate::fixtures::pipe("waste", "out", [n(0.0), n(-300.0), n(0.0)], [0.0, 0.0, -1.0], 100.0),
                crate::fixtures::pipe("cold", "in", [n(150.0), n(0.0), n(200.0)], [0.0, 1.0, 0.0], 20.0)
            ]
        }),
    ));
    // A washbasin on its pedestal.
    families.push((
        w(msg!("Washbasin")),
        json!({
            "category": "plumbing",
            "kind": "lav",
            "parameters": [size(&width, 600.0), size(&depth, 450.0), size(&height, 850.0)],
            "types": {"600 x 450": {}, "500 x 400": {&width: 500, &depth: 400}},
            "forms": [
                block([neg(&half_w), neg(&depth), f(half_w.clone()), n(0.0)], f(format!("{height} - 160")), f(height.clone()), &porcelain),
                {"circle": {"centre": [0, -150], "radius": 90}, "from": 0, "to": format!("{height} - 160"), "material": porcelain}
            ],
            // Its waste and its cold water in the wall behind the pedestal.
            "connectors": [
                crate::fixtures::pipe("waste", "out", [n(0.0), n(0.0), f(format!("{height} - 300"))], [0.0, 1.0, 0.0], 40.0),
                crate::fixtures::pipe("cold", "in", [n(-100.0), n(0.0), f(format!("{height} - 200"))], [0.0, 1.0, 0.0], 20.0)
            ]
        }),
    ));
    // A bathtub along a wall: its bottom, and its four sides round the tub.
    let rim = height.clone();
    let inner = format!("-({width}) + 60");
    families.push((
        w(msg!("Bathtub")),
        json!({
            "category": "plumbing",
            "kind": "bath",
            "parameters": [size(&length, 1700.0), size(&width, 750.0), size(&height, 560.0)],
            "types": {"1700 x 750": {}, "1500 x 700": {&length: 1500, &width: 700}},
            "forms": [
                block([neg(&half_l), neg(&width), f(half_l.clone()), n(0.0)], n(0.0), n(120.0), &porcelain),
                block([neg(&half_l), n(-60.0), f(half_l.clone()), n(0.0)], n(120.0), f(rim.clone()), &porcelain),
                block([neg(&half_l), neg(&width), f(half_l.clone()), f(inner.clone())], n(120.0), f(rim.clone()), &porcelain),
                block([neg(&half_l), f(inner.clone()), f(format!("-({length}) / 2 + 60")), n(-60.0)], n(120.0), f(rim.clone()), &porcelain),
                block([f(format!("{length} / 2 - 60")), f(inner.clone()), f(half_l), n(-60.0)], n(120.0), f(rim), &porcelain)
            ],
            // Its waste through the floor at one end, and the mixer's cold and hot water in the wall above that end.
            "connectors": [
                crate::fixtures::pipe("waste", "out", [f(format!("-({length}) / 2 + 150")), f(format!("-({width}) / 2")), n(0.0)], [0.0, 0.0, -1.0], 40.0),
                crate::fixtures::pipe("cold", "in", [f(format!("-({length}) / 2 + 100")), n(0.0), f(format!("{height} + 200"))], [0.0, 1.0, 0.0], 20.0),
                crate::fixtures::pipe("hot", "in", [f(format!("-({length}) / 2 + 250")), n(0.0), f(format!("{height} + 200"))], [0.0, 1.0, 0.0], 20.0)
            ]
        }),
    ));
    families.extend(hosted_library(language));
    families.extend(crate::fixtures::library(language));
    families.extend(crate::routing::starters::library(language));
    families.extend(crate::plants::generic::library(language));
    families.push(crate::fascia::starters::family(language));
    families.extend(crate::truss::starters::library(language));
    families.extend(crate::gutter::starters::library(language));
    families.extend(crate::irrigation::starters::library(language));
    families.into_iter().filter_map(|(name, v)| serde_json::from_value(v).ok().map(|f| (name, f))).collect()
}

/// The doors and windows a new project starts with, in `language`: a single door, a double door, a sliding door, a
/// fixed window, a casement window and a sliding window, each with several sizes and saying how it opens. Their forms
/// stand in the opening's axes (x along the wall from the middle of the opening, y across it, 0 in the middle of the
/// wall and + toward its exterior, z up from the sill), and they take the thickness of the wall they're in,
/// `Wall Thickness`, as theirs.
fn hosted_library(language: crate::language::Language) -> Vec<(String, Value)> {
    use serde_json::json;
    // The subcategory a door's swing and a window's opening lines are drawn in, as Revit's: its English name, as `Width` is.
    const OPENING: &str = "Opening";
    let w = |s: &str| language.word(s).to_string();
    let (frame, depth, leaf) = (w(msg!("Frame Width")), w(msg!("Frame Depth")), w(msg!("Leaf Thickness")));
    let (frame_mat, leaf_mat, glass, metal, timber) =
        (w(msg!("Frame Material")), w(msg!("Leaf Material")), w(msg!("Glass")), w(msg!("Metal")), w("Timber"));
    let (width, height, wall, sill) = (WIDTH, HEIGHT, WALL, SILL);
    let size = |name: &str, value: f64| json!({"name": name, "value": value});
    let material = |name: &str, value: &str| json!({"name": name, "kind": "material", "value": value});
    // A box from `x.0` to `x.1` along, `y.0` to `y.1` across and `z.0` up to `z.1`, each a formula, made of `m`.
    let block = |x: [&str; 2], y: [&str; 2], z: [&str; 2], m: &str| json!({"profile": [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], "from": z[0], "to": z[1], "material": m});
    // What draws a box, as `block` does.
    type Block<'a> = &'a dyn Fn([&str; 2], [&str; 2], [&str; 2], &str) -> Value;
    // The frame of a door: two jambs and a head across the wall's thickness, in the opening's width and height.
    let (left, right) = (format!("-{width} / 2 + {frame}"), format!("{width} / 2 - {frame}"));
    let (half_w, minus_half_w) = (format!("{width} / 2"), format!("-{width} / 2"));
    let (half_t, minus_half_t) = (format!("{wall} / 2"), format!("-{wall} / 2"));
    let under_head = format!("{height} - {frame}");
    let door_frame = |bx: Block<'_>| {
        vec![
            bx([&minus_half_w, &left], [&minus_half_t, &half_t], ["0", &under_head], &frame_mat),
            bx([&right, &half_w], [&minus_half_t, &half_t], ["0", &under_head], &frame_mat),
            bx([&minus_half_w, &half_w], [&minus_half_t, &half_t], [&under_head, height], &frame_mat),
        ]
    };
    let leaf_y = [format!("-{leaf} / 2"), format!("{leaf} / 2")];
    let (face_in, face_out) = (format!("-{leaf} / 2 - 55"), format!("{leaf} / 2 + 55"));
    let handle = |x: [&str; 2], bx: Block<'_>| {
        vec![bx(x, [&leaf_y[1], &face_out], ["1000", "1030"], &metal), bx(x, [&face_in, &leaf_y[0]], ["1000", "1030"], &metal)]
    };
    let sizes = |names: &[(&str, f64, f64)]| -> Value {
        names.iter().map(|(n, wd, h)| (n.to_string(), json!({width: wd, height: h}))).collect::<serde_json::Map<String, Value>>().into()
    };
    // Flip arrows, a door's and a window's usual ones.
    let arrow = |way, door| json!({"flip": crate::flips::FlipArrow::usual(way, door, [0.0; 3])});
    let facing_arrow = arrow(crate::flips::FlipWay::Facing, true);
    let mut out = Vec::new();

    // A single door, hinged on the jamb toward the wall's start and swinging to its exterior.
    let run = format!("{width} - 2 * {frame}");
    let mut forms = door_frame(&block);
    forms.push(block([&left, &right], [&leaf_y[0], &leaf_y[1]], ["0", &under_head], &leaf_mat));
    forms.extend(handle([&format!("{width} / 2 - {frame} - 120"), &format!("{width} / 2 - {frame} - 40")], &block));
    out.push((
        w(msg!("Single Door")),
        json!({
            "category": "door",
            "operation": "swing",
            "parameters": [size(width, 900.0), size(height, 2100.0), size(sill, 0.0), size(&frame, 50.0), size(&leaf, 40.0), material(&frame_mat, &timber), material(&leaf_mat, &timber)],
            "types": sizes(&[("900 x 2100", 900.0, 2100.0), ("800 x 2100", 800.0, 2100.0), ("1000 x 2100", 1000.0, 2100.0)]),
            "forms": forms,
            "symbols": [
                {"line": [[&left, &half_t], [&left, &format!("{wall} / 2 + {run}")]], "subcategory": OPENING},
                {"arc": {"centre": [&left, &half_t], "radius": &run, "from": 0, "to": 90}, "subcategory": OPENING},
                arrow(crate::flips::FlipWay::Hand, true),
                facing_arrow
            ]
        }),
    ));

    // A double door: two leaves, each hinged on its jamb, meeting in the middle.
    let each = format!("({width} - 2 * {frame}) / 2");
    let mut forms = door_frame(&block);
    forms.push(block([&left, "-1"], [&leaf_y[0], &leaf_y[1]], ["0", &under_head], &leaf_mat));
    forms.push(block(["1", &right], [&leaf_y[0], &leaf_y[1]], ["0", &under_head], &leaf_mat));
    forms.extend(handle(["-120", "-40"], &block));
    forms.extend(handle(["40", "120"], &block));
    out.push((
        w(msg!("Double Door")),
        json!({
            "category": "door",
            "operation": "double-swing",
            "parameters": [size(width, 1500.0), size(height, 2100.0), size(sill, 0.0), size(&frame, 50.0), size(&leaf, 40.0), material(&frame_mat, &timber), material(&leaf_mat, &timber)],
            "types": sizes(&[("1500 x 2100", 1500.0, 2100.0), ("1200 x 2100", 1200.0, 2100.0), ("1800 x 2100", 1800.0, 2100.0)]),
            "forms": forms,
            "symbols": [
                {"line": [[&left, &half_t], [&left, &format!("{wall} / 2 + {each}")]], "subcategory": OPENING},
                {"arc": {"centre": [&left, &half_t], "radius": &each, "from": 0, "to": 90}, "subcategory": OPENING},
                {"line": [[&right, &half_t], [&right, &format!("{wall} / 2 + {each}")]], "subcategory": OPENING},
                {"arc": {"centre": [&right, &half_t], "radius": &each, "from": 90, "to": 180}, "subcategory": OPENING},
                // The same left and right, so it turns over front to back alone, as the windows that are do.
                facing_arrow
            ]
        }),
    ));

    // A sliding door (porta de correr): two leaves on two tracks in the frame, overlapping 50 in the middle; the one
    // toward the exterior slides past the other. The plan draws each leaf on its track.
    let (past_l, past_r) = ("25", "-25");
    let inner_track = [format!("-{leaf} - 5"), "-5".to_string()];
    let outer_track = ["5".to_string(), format!("{leaf} + 5")];
    let (inner_y, outer_y) = (format!("-{leaf} / 2 - 5"), format!("{leaf} / 2 + 5"));
    let mut forms = door_frame(&block);
    forms.push(block([&left, past_l], [&inner_track[0], &inner_track[1]], ["0", &under_head], &leaf_mat));
    forms.push(block([past_r, &right], [&outer_track[0], &outer_track[1]], ["0", &under_head], &leaf_mat));
    forms.push(block(["15", "55"], [&outer_track[1], &format!("{leaf} + 30")], ["1000", "1150"], &metal));
    out.push((
        w(msg!("Sliding Door")),
        json!({
            "category": "door",
            "operation": "sliding",
            "parameters": [size(width, 2000.0), size(height, 2100.0), size(sill, 0.0), size(&frame, 50.0), size(&leaf, 40.0), material(&frame_mat, &metal), material(&leaf_mat, &glass)],
            "types": sizes(&[("2000 x 2100", 2000.0, 2100.0), ("1500 x 2100", 1500.0, 2100.0), ("2400 x 2100", 2400.0, 2100.0)]),
            "forms": forms,
            "symbols": [
                {"line": [[&left, &inner_y], [past_l, &inner_y]], "subcategory": OPENING},
                {"line": [[past_r, &outer_y], [&right, &outer_y]], "subcategory": OPENING},
                arrow(crate::flips::FlipWay::Hand, true),
                facing_arrow
            ]
        }),
    ));

    // The frame of a window: its jambs, its head and its sill, as deep as it says or as the wall is, if that's less.
    let deep = format!("min({depth}, {wall})");
    let (half_d, minus_half_d) = (format!("{deep} / 2"), format!("-{deep} / 2"));
    let (inner_l, inner_r, inner_b, inner_t) = (left.clone(), right.clone(), frame.clone(), under_head.clone());
    let window_frame = |bx: Block<'_>| {
        vec![
            bx([&minus_half_w, &inner_l], [&minus_half_d, &half_d], ["0", height], &frame_mat),
            bx([&inner_r, &half_w], [&minus_half_d, &half_d], ["0", height], &frame_mat),
            bx([&inner_l, &inner_r], [&minus_half_d, &half_d], [&inner_t, height], &frame_mat),
            bx([&inner_l, &inner_r], [&minus_half_d, &half_d], ["0", &inner_b], &frame_mat),
        ]
    };
    let window_sizes = sizes(&[("1200 x 1500", 1200.0, 1500.0), ("600 x 900", 600.0, 900.0), ("1800 x 1200", 1800.0, 1200.0)]);
    let mut types = window_sizes.clone();
    if let Some(t) = types.as_object_mut() {
        for (name, at) in [("600 x 900", 1100.0), ("1800 x 1200", 1000.0)] {
            if let Some(Value::Object(set)) = t.get_mut(name) {
                set.insert(sill.into(), json!(at));
            }
        }
    }
    let pane = |x: [&str; 2], z: [&str; 2]| block(x, ["-3", "3"], z, &glass);

    // A fixed window: its frame round one pane.
    let mut forms = window_frame(&block);
    forms.push(pane([&inner_l, &inner_r], [&inner_b, &inner_t]));
    out.push((
        w(msg!("Fixed Window")),
        json!({
            "category": "window",
            "operation": "fixed",
            "parameters": [size(width, 1200.0), size(height, 1500.0), size(sill, 900.0), size(&frame, 50.0), size(&depth, 90.0), material(&frame_mat, &timber)],
            "types": types.clone(),
            "forms": forms,
            "symbols": [facing_arrow]
        }),
    ));

    // A casement window: two sashes meeting in the middle, each a box with a void through it, its bars 40 wide
    // (20 where the sashes meet), and its pane after the void, so the void leaves it whole; the void cuts the sash alone.
    let mut forms = window_frame(&block);
    let sash = |outer: [&str; 2], bars: [i32; 2]| -> Vec<Value> {
        let inside = [format!("({}) + {}", outer[0], bars[0]), format!("({}) - {}", outer[1], bars[1])];
        let (low, high) = (format!("{inner_b} + 40"), format!("{inner_t} - 40"));
        let mut hole = block([&inside[0], &inside[1]], ["-30", "30"], [&low, &high], "");
        hole["void"] = json!(true);
        // The sash's light: it cuts the sash, and leaves the wall to the opening's rectangle (F10d).
        hole["cuts"] = json!("forms");
        vec![block(outer, ["-20", "20"], [&inner_b, &inner_t], &frame_mat), hole, pane([&inside[0], &inside[1]], [&low, &high])]
    };
    forms.extend(sash([&inner_l, "-1"], [40, 20]));
    forms.extend(sash(["1", &inner_r], [20, 40]));
    out.push((
        w(msg!("Casement Window")),
        json!({
            "category": "window",
            "operation": "double-swing",
            "parameters": [size(width, 1200.0), size(height, 1500.0), size(sill, 900.0), size(&frame, 50.0), size(&depth, 90.0), material(&frame_mat, &timber)],
            "types": types.clone(),
            "forms": forms,
            "symbols": [facing_arrow]
        }),
    ));

    // A sliding window (janela de correr): two sashes on two tracks, each a frame of bars 40 wide round its pane,
    // overlapping 40 in the middle; the one toward the exterior slides past the other.
    let mut forms = window_frame(&block);
    let (low, high) = (format!("{inner_b} + 40"), format!("{inner_t} - 40"));
    let sliding_sash = |x: [&str; 2], y: [&str; 2]| -> Vec<Value> {
        let (stile_l, stile_r) = (format!("({}) + 40", x[0]), format!("({}) - 40", x[1]));
        let middle = format!("(({}) + ({})) / 2", y[0], y[1]);
        let pane_y = [format!("{middle} - 3"), format!("{middle} + 3")];
        vec![
            block([x[0], &stile_l], y, [&inner_b, &inner_t], &frame_mat),
            block([&stile_r, x[1]], y, [&inner_b, &inner_t], &frame_mat),
            block([&stile_l, &stile_r], y, [&inner_b, &low], &frame_mat),
            block([&stile_l, &stile_r], y, [&high, &inner_t], &frame_mat),
            block([&stile_l, &stile_r], [&pane_y[0], &pane_y[1]], [&low, &high], &glass),
        ]
    };
    let (track_in, track_out) = ([format!("-{deep} / 2 + 5"), "-2".to_string()], ["2".to_string(), format!("{deep} / 2 - 5")]);
    forms.extend(sliding_sash([&inner_l, "20"], [&track_in[0], &track_in[1]]));
    forms.extend(sliding_sash(["-20", &inner_r], [&track_out[0], &track_out[1]]));
    let (in_y, out_y) = (format!("-{deep} / 4"), format!("{deep} / 4"));
    out.push((
        w(msg!("Sliding Window")),
        json!({
            "category": "window",
            "operation": "sliding",
            "parameters": [size(width, 1200.0), size(height, 1500.0), size(sill, 900.0), size(&frame, 50.0), size(&depth, 90.0), material(&frame_mat, &metal)],
            "types": types,
            "forms": forms,
            "symbols": [
                {"line": [[&inner_l, &in_y], ["20", &in_y]], "subcategory": OPENING},
                {"line": [["-20", &out_y], [&inner_r, &out_y]], "subcategory": OPENING},
                arrow(crate::flips::FlipWay::Hand, false),
                facing_arrow
            ]
        }),
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with<'a>(values: &'a [(&'a str, f64)]) -> impl FnMut(&str) -> Result<f64, String> + 'a {
        move |n: &str| values.iter().find(|(k, _)| *k == n).map(|(_, v)| *v).ok_or_else(|| format!("no `{n}`"))
    }

    #[test]
    fn formulas_read_as_revits_do() {
        let values = [("Width", 1000.0), ("Leg Height", 700.0)];
        for (formula, want) in [
            ("Width / 2 + 10", 510.0),
            ("2 + 3 * 4", 14.0),
            ("(2 + 3) * 4", 20.0),
            ("-Width + 1", -999.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("Leg Height - 2*3", 694.0),
            ("if(Width > 1000, 4, 2)", 2.0),
            ("if(Width >= 1000, 4, 2)", 4.0),
            ("if (Width = 1000, 1, 0)", 1.0),
            ("not(Width < 1000)", 1.0),
            ("and(1, 0) + or(1, 0)", 1.0),
            ("sqrt(16) + abs(-2) + min(3, 5) + max(3, 5)", 14.0),
            ("round(2.5) + roundup(2.1) + rounddown(2.9)", 8.0),
            // 48" over 16" is 3 and 84" over 6" is 14, whatever the millimetres' last bits say.
            ("roundup(1219.2 / 406.4)", 3.0),
            ("rounddown(2133.6 / 152.4)", 14.0),
            ("roundup(3.000001)", 4.0),
            ("rounddown(2.999999)", 2.0),
            ("sin(30) + cos(60)", 1.0),
            ("pi() * 0", 0.0),
            // The branch not taken isn't worked out.
            ("if(Width > 0, 1, 1 / 0)", 1.0),
        ] {
            let got = eval(formula, &mut with(&values)).unwrap();
            assert!((got - want).abs() < 1e-9, "{formula}: {got}, not {want}");
        }
        for (formula, says) in [
            ("Width +", "`Width +`"),
            ("Nope + 1", "Nope"),
            ("1 / 0", "isn't a number"),
            ("sqrt(-1)", "isn't a number"),
            ("if(1, 2)", "if"),
            ("frobnicate(1)", "frobnicate"),
            ("2 3", "`2 3`"),
            ("", "empty"),
        ] {
            let e = eval(formula, &mut with(&values)).unwrap_err();
            assert!(e.contains(says), "{formula}: {e}");
        }
        // Nested past reason: refused, not a stack overflow.
        let deep = format!("{}1{}", "(".repeat(10_000), ")".repeat(10_000));
        assert!(eval(&deep, &mut with(&values)).unwrap_err().contains("deep"));
    }

    /// Each symbol alone, as a plan draws it (what a front end boxes and lights it by): its mark sized by the values, none where
    /// its Visible or its Visibility Settings leave it out, or past the end of the list; the marks of all are those of each.
    #[test]
    fn a_symbol_alone_is_the_mark_the_plan_draws_it_with() {
        use crate::graphics::Detail;
        let f: Family = serde_json::from_value(json!({
            "parameters": [{"name": "Width", "value": 600}],
            "types": {"T": {}},
            "symbols": [{"line": [[0, 0], ["Width", 0]]}, {"dot": {"centre": [0, 100], "radius": 20}, "visible": 0},
                        {"text": {"at": [0, -200], "height": 100, "value": "A"}, "visibility": {"coarse": true, "medium": false, "fine": false}}],
        }))
        .unwrap();
        let values = f.values("T", &BTreeMap::new()).unwrap();
        assert_eq!(f.symbol_mark(0, &values, None).unwrap(), Some(Mark::Line { pts: vec![P2(0.0, 0.0), P2(600.0, 0.0)], style: None }));
        assert_eq!(f.symbol_mark(1, &values, None).unwrap(), None, "hidden by its Visible");
        assert!(matches!(f.symbol_mark(2, &values, Some(Detail::Coarse)).unwrap(), Some(Mark::Label { .. })));
        assert_eq!(f.symbol_mark(2, &values, Some(Detail::Fine)).unwrap(), None, "left out at Fine");
        assert_eq!(f.symbol_mark(3, &values, None).unwrap(), None, "no fourth");
        let each: Vec<Mark> = (0..3).filter_map(|i| f.symbol_mark(i, &values, Some(Detail::Coarse)).unwrap()).collect();
        let all: Vec<Mark> = f.marks_in(&values, Detail::Coarse).unwrap().into_iter().map(|(m, ..)| m).collect();
        assert_eq!(each, all);
    }

    fn table() -> Family {
        serde_json::from_value(json!({
            "parameters": [
                {"name": "Width", "value": 1000},
                {"name": "Depth", "value": 600},
                {"name": "Height", "instance": true, "value": 750},
                {"name": "Top", "formula": "Height - 30"},
                {"name": "Area", "kind": "number", "formula": "Width * Depth / 1e6"},
                {"name": "Legs", "kind": "yesno", "value": true},
                {"name": "Finish", "kind": "material", "value": "Timber"}
            ],
            "types": {"1000 x 600": {}, "Small": {"Width": 800}},
            "forms": [
                {"profile": [[0, 0], ["Width", 0], ["Width", "Depth"], [0, "Depth"]], "from": "Top", "to": "Height", "material": "Finish"},
                {"profile": [[0, 0], [50, 0], [50, 50], [0, 50]], "from": 0, "to": "Top", "visible": "Legs"}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn types_and_components_set_parameters_and_formulas_follow() {
        let f = table();
        let v = f.values("Small", &BTreeMap::from([("Height".to_string(), json!(700))])).unwrap();
        let n = |k: &str| match v.get(k) {
            Some(Val::Number(x)) => *x,
            other => panic!("{k}: {other:?}"),
        };
        assert_eq!([n("Width"), n("Depth"), n("Height"), n("Top"), n("Area"), n("Legs")], [800.0, 600.0, 700.0, 670.0, 0.48, 1.0]);
        assert_eq!(v.get("Finish"), Some(&Val::Text("Timber".into())));
        let mut cyclic = f.clone();
        cyclic.parameters[0].formula = Some("Depth + Top".into());
        cyclic.parameters[1].formula = Some("Width - 1".into());
        let e = cyclic.values("Small", &BTreeMap::new()).unwrap_err();
        assert!(e.contains("Width") && e.contains("itself"), "{e}");
        assert!(f.values("Huge", &BTreeMap::new()).unwrap_err().contains("Huge"));
    }

    #[test]
    fn long_formulas_and_long_chains_of_them_never_exhaust_the_stack() {
        // A flat sum of many terms reads; parameters each taking the next, deeper than any family
        // needs, are refused, and neither runs a small stack dry.
        let worked = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let flat = format!("1{}", " + 1".repeat(600));
                let sum = eval(&flat, &mut |_| Ok(0.0));
                let terms = format!("P{{}}{}", " + 1".repeat(500));
                let parameters: Vec<Value> = (0..64)
                    .map(|i| {
                        if i == 63 {
                            json!({"name": "P63", "value": 1})
                        } else {
                            json!({"name": format!("P{i}"), "formula": terms.replace("{}", &(i + 1).to_string())})
                        }
                    })
                    .collect();
                let f: Family = serde_json::from_value(json!({"parameters": parameters, "types": {"A": {}}})).unwrap();
                (sum, f.values("A", &BTreeMap::new()))
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(worked.0, Ok(601.0));
        assert!(worked.1.unwrap_err().contains("deep"));
    }

    #[test]
    fn a_family_too_big_to_build_is_refused() {
        let ring = |n: usize| -> Vec<Value> {
            (0..n).map(|k| (k as f64 * std::f64::consts::TAU / n as f64).sin_cos()).map(|(s, c)| json!([100.0 * c, 100.0 * s])).collect()
        };
        let f: Family =
            serde_json::from_value(json!({"types": {"A": {}}, "forms": [{"profile": ring(sketch::MAX_SKETCH + 1), "to": 10}]})).unwrap();
        assert!(f.check(&|_| true).unwrap_err().contains("more than"));
        // Many types, each building a little: past what one family may build, refused.
        let types: serde_json::Map<String, Value> = (0..MAX_TYPES).map(|k| (format!("T{k}"), json!({}))).collect();
        let form = json!({"profile": ring(MAX_PROFILE), "to": 10});
        let f: Family = serde_json::from_value(json!({"types": types, "forms": [form, form]})).unwrap();
        assert!(f.check(&|_| true).unwrap_err().contains("triangles"));
    }

    /// A closed surface's volume: the triangles' signed tetrahedra from the origin, positive while
    /// they face out.
    fn volume(tris: &[[P3; 3]]) -> f64 {
        tris.iter().map(|[a, b, c]| crate::view3d::dot(*a, crate::view3d::cross(*b, *c)) / 6.0).sum::<f64>()
    }

    #[test]
    fn forms_sweep_their_profiles_across_their_planes() {
        let f = table();
        let v = f.values("1000 x 600", &BTreeMap::new()).unwrap();
        let pieces = f.pieces(&v).unwrap();
        assert_eq!(pieces.len(), 2);
        let top = &pieces[0];
        assert_eq!((top.bottom, top.top, top.material.as_str(), top.round), (720.0, 750.0, "Timber", false));
        assert!((volume(&top.tris) - 1000.0 * 600.0 * 30.0).abs() < 1e-3, "{}", volume(&top.tris));
        assert_eq!(top.outline, [P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, 600.0), P2(0.0, 600.0)]);
        // Hidden: no leg.
        let mut no_legs = v.clone();
        no_legs.insert("Legs".into(), Val::Number(0.0));
        assert_eq!(f.pieces(&no_legs).unwrap().len(), 1);
        // Upright profiles: a back across x and z, swept along y; a rail across y and z, along x;
        // a round post, its sides one surface.
        let f: Family = serde_json::from_value(json!({
            "types": {"A": {}},
            "forms": [
                {"plane": "xz", "profile": [[0, 400], [500, 400], [500, 900], [0, 900]], "from": 0, "to": 40},
                {"plane": "yz", "profile": [[0, 0], [300, 0], [300, 100]], "from": 10, "to": 210},
                {"circle": {"centre": [100, 100], "radius": 20}, "from": 0, "to": 1000}
            ]
        }))
        .unwrap();
        let pieces = f.pieces(&f.values("A", &BTreeMap::new()).unwrap()).unwrap();
        let back = &pieces[0];
        assert!((volume(&back.tris) - 500.0 * 500.0 * 40.0).abs() < 1e-3);
        assert_eq!((back.bottom, back.top), (400.0, 900.0));
        assert_eq!(back.outline, [P2(0.0, 0.0), P2(500.0, 0.0), P2(500.0, 40.0), P2(0.0, 40.0)]);
        let rail = &pieces[1];
        assert!((volume(&rail.tris) - 300.0 * 100.0 / 2.0 * 200.0).abs() < 1e-3);
        assert_eq!(rail.outline, [P2(10.0, 0.0), P2(210.0, 0.0), P2(210.0, 300.0), P2(10.0, 300.0)]);
        let post = &pieces[2];
        let ring = crate::geom::area(&post.outline);
        assert!(
            post.round && (volume(&post.tris) - ring * 1000.0).abs() < 1e-3 && (ring / (std::f64::consts::PI * 400.0) - 1.0).abs() < 0.01
        );
        // Nothing to sweep, or a profile with no area: said.
        let mut flat = table();
        flat.forms[0].to = Expr::Formula("Top".into());
        assert!(flat.pieces(&flat.values("Small", &BTreeMap::new()).unwrap()).unwrap_err().contains("form 1"));
    }

    /// The pieces of a family of `forms`, its one type built.
    fn built(forms: Value) -> Result<Vec<Piece>, String> {
        let f: Family = serde_json::from_value(json!({"types": {"A": {}}, "parameters": [{"name": "R", "value": 300}], "forms": forms}))
            .map_err(|e| e.to_string())?;
        f.check(&|_| true)?;
        f.pieces(&f.values("A", &BTreeMap::new())?)
    }

    #[test]
    fn a_revolve_turns_its_profile_about_its_axis() {
        // A tube: a rectangle across x and z, 100 to `R` out from the z axis, turned all the way round it.
        let ring = json!([[100, 0], ["R", 0], ["R", 500], [100, 500]]);
        let tube = built(json!([{"plane": "xz", "profile": ring, "axis": [[0, 0], [0, 1]], "to": 360}])).unwrap();
        let [p] = tube.as_slice() else { panic!("{tube:?}") };
        // Its sides are polygons of 32 sides: their area is a hair under the circle's.
        let k = 16.0 * (std::f64::consts::TAU / 32.0).sin() / std::f64::consts::PI;
        let want = std::f64::consts::PI * (300.0 * 300.0 - 100.0 * 100.0) * 500.0 * k;
        assert!((volume(&p.tris) / want - 1.0).abs() < 1e-6, "{} not {want}", volume(&p.tris));
        assert_eq!((p.bottom, p.top), (0.0, 500.0));
        assert!(
            (crate::geom::area(&p.outline) / (std::f64::consts::PI * 300.0 * 300.0 * k) - 1.0).abs() < 1e-6,
            "seen from above, its rim"
        );
        // A quarter of it, closed at both ends; its axis given the other way round, or across x and y.
        let quarter = built(json!([{"plane": "xz", "profile": ring, "axis": [[0, 1], [0, 0]], "from": 0, "to": 90}])).unwrap();
        assert!((volume(&quarter[0].tris) / (want / 4.0) - 1.0).abs() < 1e-6, "{}", volume(&quarter[0].tris));
        let half = built(json!([{"profile": [[100, 0], [300, 0], [300, 50], [100, 50]], "axis": [[0, 0], [0, 1]], "to": 180}])).unwrap();
        let ring_of = std::f64::consts::PI * (300.0 * 300.0 - 100.0 * 100.0) * 50.0 * k;
        assert!((volume(&half[0].tris) / (ring_of / 2.0) - 1.0).abs() < 1e-6, "{}", volume(&half[0].tris));
        assert!((half[0].top - half[0].bottom - 300.0).abs() < 1e-6, "turned out of its plane, 300 to one side");
        // A profile across its axis, an axis of one point, a turn of nothing or more than all the way: said.
        for (form, says) in [
            (json!({"plane": "xz", "profile": [[-100, 0], [300, 0], [300, 500]], "axis": [[0, 0], [0, 1]], "to": 360}), "crosses its axis"),
            (json!({"plane": "xz", "profile": ring, "axis": [[0, 0], [0, 0]], "to": 360}), "axis"),
            (json!({"plane": "xz", "profile": ring, "axis": [[0, 0], [0, 1]], "from": 90, "to": 90}), "nothing"),
            (json!({"plane": "xz", "profile": ring, "axis": [[0, 0], [0, 1]], "to": 400}), "360"),
        ] {
            let e = built(json!([form])).unwrap_err();
            assert!(e.contains(says) && e.contains("form 1"), "{e}");
        }
    }

    #[test]
    fn a_revolve_faces_out_whatever_plane_side_and_direction_it_turns() {
        // The same tube, 100 to 300 out and 500 along: drawn across each plane, to either side of its axis, the axis given
        // either way round, from any angle: one volume, turned out.
        let k = 16.0 * (std::f64::consts::TAU / 32.0).sin();
        let want = k * (300.0 * 300.0 - 100.0 * 100.0) * 500.0;
        let across = |a0: f64, a1: f64| json!([[a0, 0], [a1, 0], [a1, 500], [a0, 500]]);
        for (plane, profile, axis) in [
            ("xz", across(100.0, 300.0), json!([[0, 0], [0, 1]])),
            ("xz", across(100.0, 300.0), json!([[0, 1], [0, 0]])),
            ("xz", across(-300.0, -100.0), json!([[0, 0], [0, 1]])),
            ("xz", across(-300.0, -100.0), json!([[0, 1], [0, 0]])),
            ("yz", across(100.0, 300.0), json!([[0, 0], [0, 1]])),
            ("yz", across(-300.0, -100.0), json!([[0, 1], [0, 0]])),
            ("xy", json!([[0, 100], [500, 100], [500, 300], [0, 300]]), json!([[0, 0], [1, 0]])),
            ("xy", json!([[0, -300], [500, -300], [500, -100], [0, -100]]), json!([[1, 0], [0, 0]])),
            ("xy", json!([[0, 100], [500, 100], [500, 300], [0, 300]]), json!([[0, 0], [1, 0]])),
        ] {
            for (from, to) in [(0, 360), (-90, 270), (30, 390)] {
                let tube = built(json!([{"plane": plane, "profile": profile, "axis": axis, "from": from, "to": to}]));
                let tube = tube.unwrap_or_else(|e| panic!("{plane} {profile} {axis}: {e}"));
                let v = volume(&tube[0].tris);
                assert!((v / want - 1.0).abs() < 1e-6, "{plane} {profile} {axis} {from} to {to}: {v} not {want}");
            }
        }
        // A part turn is closed by two caps, turned out. About an axis beside the origin, with neither cap in a plane through it
        // (a cap in one adds nothing to the volume, however it faces), the volume is the sector's only if both are.
        let sector = k / 4.0 * (300.0 * 300.0 - 100.0 * 100.0) * 500.0;
        for (from, to) in [(30, 120), (-120, -30)] {
            for axis in [json!([[1000, 0], [1000, 1]]), json!([[1000, 1], [1000, 0]])] {
                let part =
                    built(json!([{"plane": "xz", "profile": across(1100.0, 1300.0), "axis": axis, "from": from, "to": to}])).unwrap();
                let v = volume(&part[0].tris);
                assert!((v / sector - 1.0).abs() < 1e-6, "{axis} {from} to {to}: {v} not {sector}");
            }
        }
    }

    #[test]
    fn a_part_turn_about_an_upright_axis_shows_a_slice_in_plan_and_a_circle_makes_a_torus() {
        let k = 16.0 * (std::f64::consts::TAU / 32.0).sin();
        let ring = json!([[100, 0], [300, 0], [300, 500], [100, 500]]);
        let quarter = built(json!([{"plane": "xz", "profile": ring, "axis": [[0, 0], [0, 1]], "to": 90}])).unwrap();
        let outline = &quarter[0].outline;
        // 4 sin δ (R² − r²) where δ is a step's angle: a quarter of the ring, as the polygon makes it, counter-clockwise, from +x.
        assert!((crate::geom::area(outline) / (k / 4.0 * (300.0 * 300.0 - 100.0 * 100.0)) - 1.0).abs() < 1e-6, "{outline:?}");
        assert!(outline.iter().all(|p| p.0 > -1e-6 && p.1 > -1e-6), "in the first quarter: {outline:?}");
        // The same turned the other way round the axis, the other way round the plan.
        let down = built(json!([{"plane": "xz", "profile": ring, "axis": [[0, 1], [0, 0]], "to": 90}])).unwrap();
        assert!(down[0].outline.iter().all(|p| p.0 > -1e-6 && p.1 < 1e-6), "{:?}", down[0].outline);
        // A profile on the axis: a slice of a disc, its centre one of its corners.
        let wedge =
            built(json!([{"plane": "xz", "profile": [[0, 0], [300, 0], [300, 500], [0, 500]], "axis": [[0, 0], [0, 1]], "to": 90}]));
        assert!((crate::geom::area(&wedge.unwrap()[0].outline) / (k / 4.0 * 300.0 * 300.0) - 1.0).abs() < 1e-6);
        // A circle turned about an axis beside it: a torus. Its volume is its circle's area times the way its centre goes.
        let donut = built(json!([{"plane": "xz", "circle": {"centre": [500, 100], "radius": 100}, "axis": [[0, 0], [0, 1]], "to": 360}]));
        let donut = donut.unwrap();
        let (v, exact) = (volume(&donut[0].tris), 2.0 * std::f64::consts::PI.powi(2) * 500.0 * 100.0 * 100.0);
        assert!((v / exact - 1.0).abs() < 0.03, "{v} not about {exact}");
        assert_eq!((donut[0].bottom, donut[0].top), (0.0, 200.0), "its circle's lowest and highest");
        // A mesh has no axis to turn about, and a form of more than one kind is still refused.
        let f: Family = serde_json::from_value(
            json!({"types": {"A": {}}, "forms": [{"mesh": [[[0, 0, 0], [1, 0, 0], [0, 1, 0]]], "axis": [[0, 0], [0, 1]]}]}),
        )
        .unwrap();
        assert!(f.check(&|_| true).unwrap_err().contains("axis"));
    }

    #[test]
    fn a_void_cuts_the_forms_it_passes_through_and_shows_nothing_itself() {
        let slab = json!({"profile": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "from": 0, "to": 100});
        let hole = |shown: Value| json!({"profile": [[400, 400], [600, 400], [600, 600], [400, 600]], "from": -10, "to": 110, "void": true, "visible": shown});
        let cut = built(json!([slab, hole(json!(1))])).unwrap();
        let [p] = cut.as_slice() else { panic!("{cut:?}") };
        assert!((volume(&p.tris) - (1000.0 * 1000.0 - 200.0 * 200.0) * 100.0).abs() < 1e-3, "{}", volume(&p.tris));
        // Hidden, it cuts nothing; away from the slab, nothing is cut.
        assert!((volume(&built(json!([slab, hole(json!(0))])).unwrap()[0].tris) - 1e8).abs() < 1e-3);
        let away = json!({"profile": [[2000, 0], [2100, 0], [2100, 100], [2000, 100]], "to": 100, "void": true});
        assert!((volume(&built(json!([slab, away])).unwrap()[0].tris) - 1e8).abs() < 1e-3);
        // A void cuts what's listed before it: a form after it is whole, as a pane in the hole of a sash.
        let pane = json!({"profile": [[450, 450], [550, 450], [550, 550], [450, 550]], "from": 0, "to": 100});
        let both = built(json!([slab, hole(json!(1)), pane])).unwrap();
        assert_eq!(both.len(), 2);
        assert!((volume(&both[0].tris) - 9.6e7).abs() < 1e-3 && (volume(&both[1].tris) - 100.0 * 100.0 * 100.0).abs() < 1e-3);
        // A round bowl out of a block, as a basin's: what's left is the block less the bowl.
        let block = json!({"profile": [[-300, -300], [300, -300], [300, 300], [-300, 300]], "from": 0, "to": 200});
        let bowl = json!({"plane": "xz", "profile": [[0, 50], [200, 50], [200, 250], [0, 250]], "axis": [[0, 0], [0, 1]], "to": 360, "void": true});
        let basin = built(json!([block, bowl])).unwrap();
        let k = 16.0 * (std::f64::consts::TAU / 32.0).sin();
        assert!((volume(&basin[0].tris) - (600.0 * 600.0 * 200.0 - k * 200.0 * 200.0 * 150.0)).abs() < 1.0, "{}", volume(&basin[0].tris));
    }

    #[test]
    fn voids_of_many_triangles_never_exhaust_the_stack() {
        // Two revolves of 64 corners each, the one cutting the other, on a small stack: done, and quickly.
        let ring: Vec<Value> = (0..MAX_PROFILE)
            .map(|k| (k as f64 * std::f64::consts::TAU / MAX_PROFILE as f64).sin_cos())
            .map(|(s, c)| json!([400.0 + 100.0 * c, 300.0 + 100.0 * s]))
            .collect();
        let worked = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let started = std::time::Instant::now();
                let solid = json!({"plane": "xz", "profile": ring, "axis": [[0, 0], [0, 1]], "to": 360});
                let void =
                    json!({"profile": [[-1000, -1000], [1000, -1000], [1000, 0], [-1000, 0]], "from": -10, "to": 1000, "void": true});
                (built(json!([solid, void])), started.elapsed())
            })
            .unwrap()
            .join()
            .unwrap();
        let (pieces, took) = worked;
        let pieces = pieces.unwrap();
        assert!(volume(&pieces[0].tris) > 0.0 && took.as_secs_f64() < 10.0, "{took:?}: a hang, not a slow machine");
    }
    /// A one-type lighting family holding `connectors`.
    fn lamp(connectors: Value) -> Family {
        serde_json::from_value(json!({
            "category": "lighting",
            "parameters": [{"name": "Load", "kind": "number", "value": 0}],
            "types": {"9 W": {"Load": 9}, "18 W": {"Load": 18}},
            "connectors": connectors
        }))
        .unwrap()
    }

    fn power() -> Value {
        json!({"kind": "power", "system": "power-balanced", "poles": 1, "voltage": 127, "load_va": "Load", "power_factor": 0.9,
               "classification": "lighting"})
    }

    #[test]
    fn a_family_holds_connectors_and_a_connector_reads_its_load_from_the_type() {
        let f = lamp(json!([power()]));
        assert_eq!(f.check(&|_| true), Ok(()));
        for (t, load) in [("9 W", 9.0), ("18 W", 18.0)] {
            let c = f.connector_values(t, &BTreeMap::new()).unwrap();
            assert_eq!(c.len(), 1);
            assert_eq!((c[0].kind, c[0].system, c[0].poles), (ConnectorKind::Power, Some(ConnectorSystem::PowerBalanced), 1));
            assert_eq!((c[0].voltage, c[0].load_va, c[0].power_factor), (127.0, load, 0.9));
            assert_eq!((c[0].load_va_by_phase.clone(), c[0].classification.as_str()), (vec![load], "lighting"));
        }
        // Written back as it was read, so a loaded family file keeps them.
        let back: Family = serde_json::from_value(serde_json::to_value(&f).unwrap()).unwrap();
        assert_eq!(back, f);
    }

    #[test]
    fn a_family_without_connectors_is_as_it_was() {
        let f: Family = serde_json::from_value(json!({"types": {"A": {}}})).unwrap();
        assert!(f.connectors.is_empty());
        assert_eq!(f.check(&|_| true), Ok(()));
        assert!(serde_json::to_value(&f).unwrap().get("connectors").is_none(), "an empty list isn't written");
        assert!(f.connector_values("A", &BTreeMap::new()).unwrap().is_empty());
    }

    #[test]
    fn two_power_connectors_are_refused_and_the_message_says_so() {
        let e = lamp(json!([power(), power()])).check(&|_| true).unwrap_err();
        assert!(e.contains("two power connectors") && e.contains("keep one"), "{e}");
        // A switch beside a power connector is no second power connector.
        let sw = json!({"kind": "switch", "system": "switch"});
        assert_eq!(lamp(json!([power(), sw])).check(&|_| true), Ok(()));
    }

    #[test]
    fn a_connector_is_checked_for_what_it_says() {
        let bad = |change: Value, says: &str| {
            let mut c = power();
            c.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            let e = lamp(json!([c])).check(&|_| true).unwrap_err();
            assert!(e.contains(says), "{change}: {e}");
        };
        bad(json!({"system": "switch"}), "system");
        bad(json!({"poles": 0}), "poles");
        bad(json!({"poles": 4}), "poles");
        bad(json!({"voltage": 0}), "voltage");
        bad(json!({"voltage": -127}), "voltage");
        bad(json!({"voltage": 1e12}), "voltage");
        bad(json!({"power_factor": 0}), "power factor");
        bad(json!({"power_factor": 1.5}), "power factor");
        bad(json!({"load_va": -1}), "load");
        bad(json!({"load_va": 1e300}), "load");
        bad(json!({"load_va": "Nope"}), "Nope");
        bad(json!({"load_va": [1, 2]}), "per phase");
        bad(json!({"classification": "x".repeat(MAX_TEXT + 1)}), "classification");
        let sw = |extra: Value| {
            let mut c = json!({"kind": "switch", "system": "switch"});
            c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            lamp(json!([c])).check(&|_| true)
        };
        assert_eq!(sw(json!({})), Ok(()));
        assert!(sw(json!({"load_va": 10})).unwrap_err().contains("switch"));
        assert!(sw(json!({"system": "power-balanced"})).unwrap_err().contains("system"));
        let many: Vec<Value> = (0..=MAX_CONNECTORS).map(|_| json!({"kind": "switch", "system": "switch"})).collect();
        assert!(lamp(json!(many)).check(&|_| true).unwrap_err().contains("connectors"));
    }

    #[test]
    fn an_unbalanced_connector_may_load_each_phase_differently() {
        let f = lamp(json!([{"kind": "power", "system": "power-unbalanced", "poles": 3, "voltage": 220,
                              "load_va": [1000, 2000, "Load"], "power_factor": 0.8}]));
        assert_eq!(f.check(&|_| true), Ok(()));
        let c = &f.connector_values("9 W", &BTreeMap::new()).unwrap()[0];
        assert_eq!(c.load_va_by_phase, vec![1000.0, 2000.0, 9.0]);
        assert_eq!(c.load_va, 3009.0);
        // A single number is shared out evenly; a balanced connector takes no list.
        let shared = lamp(json!([{"kind": "power", "system": "power-unbalanced", "poles": 3, "voltage": 220, "load_va": 3000}]));
        assert_eq!(shared.connector_values("9 W", &BTreeMap::new()).unwrap()[0].load_va_by_phase, vec![1000.0; 3]);
        let e = lamp(json!([{"kind": "power", "system": "power-balanced", "poles": 3, "voltage": 220, "load_va": [1, 2, 3]}]))
            .check(&|_| true)
            .unwrap_err();
        assert!(e.contains("balanced"), "{e}");
    }

    #[test]
    fn bound_choice_trial_keys_keep_exact_currency_and_empty_images_distinct() {
        use std::collections::HashSet;

        let lower = Currency::parse("922337203685477.5806").unwrap();
        let upper = Currency::parse("922337203685477.5807").unwrap();
        assert_ne!(lower, upper);
        assert_eq!(lower.number().to_bits(), upper.number().to_bits());
        let prices = HashSet::from([lower, upper].map(|price| ChoiceTrialInput::from(Val::Currency(price))));
        assert_eq!(prices.len(), 2, "exact prices need separate trial keys even when their numeric projections coincide");

        let empty_image = ChoiceTrialInput::from(Val::Empty);
        let zero = ChoiceTrialInput::from(Val::Number(0.0));
        let empty_text = ChoiceTrialInput::from(Val::Text(String::new()));
        assert_eq!(HashSet::from([empty_image, zero, empty_text]).len(), 3);
    }
}
