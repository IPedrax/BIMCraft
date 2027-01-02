//! The parameters every project has a field for from the start ([`ALL`]). A type's: Type Mark, a short name for it (W1 for every
//! wall of one build-up), Type Comments, Description, who makes it and how it is rated. An element's own: Mark and Comments,
//! and what a door or a room is listed by. Tags and schedules read them like any other. Each is a project parameter of text
//! under a GUID of its own that is the same in every project, so files that both have it agree on it, and is made with the
//! first value given, so a project that uses none holds nothing for it. Doors, windows, fascias and bars hold their Mark
//! themselves (`Opening.mark`), as they did.
//!
//! Which categories have which, and what that goes by: docs/areas/parameters.md.

use std::borrow::Cow;

use bimcraft_i18n::msg;
use serde_json::Value;

use crate::family::{Group, Under};
use crate::library::{Entry, Kind as LibKind};
use crate::model::{Element, Guid, Id, Model, ParameterKind, ProjectParameter, Scope};

/// What it is called until the project renames it.
pub const TYPE_MARK: &str = msg!("Type Mark");
/// An element's own mark, where its category has none of its own.
pub const MARK: &str = msg!("Mark");
/// What is noted of an element.
pub const COMMENTS: &str = msg!("Comments");
/// What is noted of a type.
pub const TYPE_COMMENTS: &str = msg!("Type Comments");
/// What a type is, in words.
pub const DESCRIPTION: &str = msg!("Description");
/// Who makes it.
pub const MANUFACTURER: &str = msg!("Manufacturer");
/// Its maker's name or number for it.
pub const MODEL: &str = msg!("Model");
/// Where its maker describes it.
pub const URL: &str = msg!("URL");

/// The type mark's GUID in every project.
pub const GUID: Guid = Guid::from_u128(0x6e95_08c5_5666_449c_b72c_8473_9fe8_933f);
/// The mark's.
pub const MARK_GUID: Guid = Guid::from_u128(0x2f0a_7c1e_93d4_4b68_8e15_d07b_64ac_f921);
/// The comments'.
pub const COMMENTS_GUID: Guid = Guid::from_u128(0xb1d3_5e80_27fa_4c96_a4e2_185c_9f3b_706d);

/// A parameter every project has.
pub struct Given {
    /// Its name until the project renames it: in English, as every field's is, by which a tag type or a schedule may name it
    /// before the parameter is there.
    pub name: &'static str,
    pub guid: Guid,
    pub scope: Scope,
    /// What it says it is, in the project's language where that has it.
    says: &'static str,
    pub categories: &'static [&'static str],
    /// The heading Properties has it under.
    group: Group,
}

impl Given {
    /// The parameter it is in `m`, for its categories.
    pub fn parameter(&self, m: &Model) -> ProjectParameter {
        let mut categories: Vec<String> = self.categories.iter().map(ToString::to_string).collect();
        categories.sort();
        ProjectParameter {
            kind: ParameterKind::Text,
            categories,
            description: m.language.word(self.says).into(),
            group: Some(Under::Group(self.group)),
            scope: self.scope,
            ..ProjectParameter::default()
        }
    }
}

static OF_TYPE_MARK: Given = Given {
    name: TYPE_MARK,
    guid: GUID,
    scope: Scope::Type,
    says: msg!("A short name for the type, which tags and schedules show"),
    categories: &CATEGORIES,
    group: Group::IdentityData,
};

static OF_TYPE_COMMENTS: Given = Given {
    name: TYPE_COMMENTS,
    guid: Guid::from_u128(0x0968_8d0d_ebee_47b5_b910_4486_0f7e_124f),
    scope: Scope::Type,
    says: msg!("What there is to say of the type"),
    categories: &TYPED,
    group: Group::IdentityData,
};

static OF_DESCRIPTION: Given = Given {
    name: DESCRIPTION,
    guid: Guid::from_u128(0xe672_2a14_f086_4b4a_badd_6ea7_5c12_33e5),
    scope: Scope::Type,
    says: msg!("What the type is, in words"),
    categories: &TYPED,
    group: Group::IdentityData,
};

static OF_MANUFACTURER: Given = Given {
    name: MANUFACTURER,
    guid: Guid::from_u128(0xee18_0b89_71da_4a04_9787_cc62_c752_0964),
    scope: Scope::Type,
    says: msg!("Who makes it"),
    categories: &BOUGHT,
    group: Group::IdentityData,
};

static OF_MODEL: Given = Given {
    name: MODEL,
    guid: Guid::from_u128(0xbb60_4c57_018d_41f5_ab72_c0ec_2c4a_134a),
    scope: Scope::Type,
    says: msg!("Its maker's name or number for it"),
    categories: &BOUGHT,
    group: Group::IdentityData,
};

static OF_URL: Given = Given {
    name: URL,
    guid: Guid::from_u128(0xf606_7230_90c4_4493_8d04_00dc_41ca_8973),
    scope: Scope::Type,
    says: msg!("The web page that describes it"),
    categories: &BOUGHT,
    group: Group::IdentityData,
};

/// A type's, as Revit has it. The Door Schedule of an earlier version made one of each door's own under another GUID
/// (4c1e7a92-08db-4f35-9d60-e2b751c83fa4): a project that has that keeps it.
pub(crate) static FIRE_RATING: Given = Given {
    name: msg!("Fire Rating"),
    guid: Guid::from_u128(0x4bc2_9752_63ea_4a4f_a66a_51e5_50b0_e464),
    scope: Scope::Type,
    says: msg!("How long it withstands a fire, as the code writes it"),
    categories: &FIRE_RATED,
    group: Group::IdentityData,
};

static ACOUSTIC_RATING: Given = Given {
    name: msg!("Acoustic Rating"),
    guid: Guid::from_u128(0x479f_95ee_6224_45c5_979a_8196_1ad0_b3c8),
    scope: Scope::Type,
    says: msg!("How much sound it keeps out, as the code writes it"),
    categories: &SOUND_RATED,
    group: Group::IdentityData,
};

static OF_MARK: Given = Given {
    name: MARK,
    guid: MARK_GUID,
    scope: Scope::Instance,
    says: msg!("A short name for this one, which tags and schedules show"),
    categories: &MARKED,
    group: Group::IdentityData,
};

static OF_COMMENTS: Given = Given {
    name: COMMENTS,
    guid: COMMENTS_GUID,
    scope: Scope::Instance,
    says: msg!("What there is to say of this one"),
    categories: &COMMENTED,
    group: Group::IdentityData,
};

static FRAME_TYPE: Given = Given {
    name: msg!("Frame Type"),
    guid: Guid::from_u128(0x5e3d_ec91_5b41_4ec8_ab59_8a67_2b9a_a288),
    scope: Scope::Instance,
    says: msg!("The kind of frame round the door"),
    categories: &["door"],
    group: Group::Construction,
};

static DOOR_FINISH: Given = Given {
    name: msg!("Door Finish"),
    guid: Guid::from_u128(0x4146_10f0_dceb_453d_8e4d_467f_d5eb_59f1),
    scope: Scope::Instance,
    says: msg!("What the leaf and the frame are finished with"),
    categories: &["door"],
    group: Group::MaterialsAndFinishes,
};

pub(crate) static HARDWARE_SET: Given = Given {
    name: msg!("Hardware Set"),
    guid: Guid::from_u128(0x93b5_d60f_2e47_4a18_b7c3_0f8a_6d29_e15b),
    scope: Scope::Instance,
    says: msg!("The set of hinges, lock and closer it takes"),
    categories: &["door"],
    group: Group::IdentityData,
};

static DEPARTMENT: Given = Given {
    name: msg!("Department"),
    guid: Guid::from_u128(0x4d10_2154_3cfb_4a9f_ab4a_0546_ec10_1531),
    scope: Scope::Instance,
    says: msg!("Who the room belongs to in the building"),
    categories: &["room"],
    group: Group::IdentityData,
};

static OCCUPANCY: Given = Given {
    name: msg!("Occupancy"),
    guid: Guid::from_u128(0x3274_f812_9b04_4d41_927b_c1f9_17a2_7ee7),
    scope: Scope::Instance,
    says: msg!("What the room is used for, as the code sorts uses"),
    categories: &["room"],
    group: Group::IdentityData,
};

static OCCUPANT: Given = Given {
    name: msg!("Occupant"),
    guid: Guid::from_u128(0xe143_5dda_74d5_4c94_a236_f55d_e41b_c2f9),
    scope: Scope::Instance,
    says: msg!("Who uses the room"),
    categories: &["room"],
    group: Group::IdentityData,
};

pub(crate) static FLOOR_FINISH: Given = Given {
    name: msg!("Floor Finish"),
    guid: Guid::from_u128(0x0ad8_4f63_b19c_4e72_85fd_71c6_3e0b_a294),
    scope: Scope::Instance,
    says: msg!("What the room's floor is finished with"),
    categories: &["room"],
    group: Group::MaterialsAndFinishes,
};

pub(crate) static BASE_FINISH: Given = Given {
    name: msg!("Base Finish"),
    guid: Guid::from_u128(0xd72c_95e1_640a_4b8f_a3e9_18d4_fb57_0c36),
    scope: Scope::Instance,
    says: msg!("What runs along the foot of its walls"),
    categories: &["room"],
    group: Group::MaterialsAndFinishes,
};

pub(crate) static WALL_FINISH: Given = Given {
    name: msg!("Wall Finish"),
    guid: Guid::from_u128(0x5e81_0b3d_f7a6_4c29_92b4_c60d_18ea_7f53),
    scope: Scope::Instance,
    says: msg!("What the room's walls are finished with"),
    categories: &["room"],
    group: Group::MaterialsAndFinishes,
};

pub(crate) static CEILING_FINISH: Given = Given {
    name: msg!("Ceiling Finish"),
    guid: Guid::from_u128(0xb846_2fd9_1c70_4d5e_8a1b_9e35_a7f2_64c8),
    scope: Scope::Instance,
    says: msg!("What the room's ceiling is finished with"),
    categories: &["room"],
    group: Group::MaterialsAndFinishes,
};

/// All of them, in the order Properties has them.
pub static ALL: [&Given; 20] = [
    &OF_TYPE_MARK,
    &OF_TYPE_COMMENTS,
    &OF_DESCRIPTION,
    &OF_MANUFACTURER,
    &OF_MODEL,
    &OF_URL,
    &FIRE_RATING,
    &ACOUSTIC_RATING,
    &OF_MARK,
    &OF_COMMENTS,
    &FRAME_TYPE,
    &DOOR_FINISH,
    &HARDWARE_SET,
    &DEPARTMENT,
    &OCCUPANCY,
    &OCCUPANT,
    &FLOOR_FINISH,
    &BASE_FINISH,
    &WALL_FINISH,
    &CEILING_FINISH,
];

/// The categories whose types have a mark.
pub const CATEGORIES: [&str; 28] = [
    "wall",
    "floor",
    "ceiling",
    "roof",
    "toposolid",
    "door",
    "window",
    "column",
    "component",
    "railing",
    "structuralcolumn",
    "footing",
    "beam",
    "connection",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
    "soffit",
    "downspout",
    "truss",
    "irrigationpipe",
    "creeper",
];

/// The categories whose types hold what is said of them. A toposolid's type is no entry of the library, so nothing can be
/// given to it yet; a hardscape's is a floor's.
const TYPED: [&str; 27] = [
    "wall",
    "floor",
    "ceiling",
    "roof",
    "door",
    "window",
    "column",
    "component",
    "railing",
    "structuralcolumn",
    "footing",
    "beam",
    "connection",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
    "soffit",
    "downspout",
    "truss",
    "irrigationpipe",
    "creeper",
];

/// Those of them that may be of one maker's: not what is poured on site.
const BOUGHT: [&str; 25] = [
    "wall",
    "floor",
    "ceiling",
    "roof",
    "door",
    "window",
    "column",
    "component",
    "railing",
    "structuralcolumn",
    "beam",
    "connection",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
    "soffit",
    "downspout",
    "truss",
    "irrigationpipe",
    "creeper",
];

/// The categories IFC's common sets have a `FireRating` for, of those with types.
const FIRE_RATED: [&str; 11] =
    ["wall", "floor", "ceiling", "roof", "soffit", "door", "window", "column", "structuralcolumn", "beam", "component"];

/// Those that part one room from another: what IFC has an `AcousticRating` for.
const SOUND_RATED: [&str; 6] = ["wall", "floor", "ceiling", "roof", "door", "window"];

/// The categories whose elements have a Mark by this: every built one but rooms, which have a number, and those that hold
/// one of their own.
const MARKED: [&str; 28] = [
    "wall",
    "floor",
    "hardscape",
    "ceiling",
    "roof",
    "toposolid",
    "column",
    "component",
    "stair",
    "ramp",
    "railing",
    "mass",
    "structuralcolumn",
    "footing",
    "beam",
    "connection",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
    "soffit",
    "irrigationpipe",
    "creeper",
];

/// The categories whose elements have Comments: every built one, and rooms.
const COMMENTED: [&str; 34] = [
    "wall",
    "floor",
    "hardscape",
    "ceiling",
    "roof",
    "toposolid",
    "door",
    "window",
    "room",
    "column",
    "component",
    "stair",
    "ramp",
    "railing",
    "mass",
    "structuralcolumn",
    "footing",
    "beam",
    "connection",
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
    "soffit",
    "downspout",
    "truss",
    "irrigationpipe",
    "creeper",
];

/// Those of category `cat` a project has no parameter for yet: fields all the same, with no values.
pub fn unset_of<'a>(m: &'a Model, cat: &'a str) -> impl Iterator<Item = &'static Given> + 'a {
    ALL.iter().copied().filter(move |g| unset(m, cat, g.name))
}

/// Whether `name` is one of these for category `cat` in a project that has no parameter for it yet. One the project made for
/// itself under the name is what the name means, for its categories; and for no other where it is of another kind.
pub fn unset(m: &Model, cat: &str, name: &str) -> bool {
    ALL.iter().any(|g| {
        g.name == name
            && g.categories.contains(&cat)
            && m.library.by_guid(g.guid).is_none()
            && m.parameters
                .get(name)
                .is_none_or(|p| p.scope == g.scope && p.kind == ParameterKind::Text && !p.categories.iter().any(|c| c == cat))
    })
}

/// The one of these called `name`, in a project that has made neither it nor a parameter of its own of the name.
pub(crate) fn unmade(m: &Model, name: &str) -> Option<&'static Given> {
    ALL.iter().copied().find(|g| g.name == name && m.library.by_guid(g.guid).is_none() && !m.parameters.contains_key(name))
}

/// What the project calls the one of these first called `name`: that, until it is renamed.
pub(crate) fn named<'a>(m: &'a Model, name: &'a str) -> Option<&'a str> {
    let g = ALL.iter().find(|g| g.name == name)?;
    Some(m.library.by_guid(g.guid).map_or(name, |(_, e)| e.name.as_str()))
}

/// Where the project's parameter `name` stands among these, whatever it is called now: they keep their order in Properties
/// before and after they are given a value. None for any other, which come after them.
pub fn place(m: &Model, name: &str) -> Option<usize> {
    let guid = m.library.guid(&LibKind::Parameter, name);
    ALL.iter().position(|g| guid.map_or(g.name == name, |own| own == g.guid))
}

/// Whether parameter `name` is one of these by its first name, not one the project made or renamed: the app's own word, which an
/// interface may translate.
pub fn is_given(m: &Model, name: &str) -> bool {
    ALL.iter().any(|g| g.name == name && m.library.by_guid(g.guid).map_or(!m.parameters.contains_key(name), |(_, e)| e.name == name))
}

/// `p`, a command's parameters, where the project calls one of these something else now: wherever they name a field or a
/// parameter, "Type Mark" is that one. Every doc gives it that name, and so does an agent's script. A parameter the project
/// has under the very name is what the name means.
pub(crate) fn read<'a>(m: &Model, p: &'a Value) -> Cow<'a, Value> {
    let mut p = Cow::Borrowed(p);
    for g in ALL {
        if let Some((_, e)) = m.library.by_guid(g.guid)
            && e.kind == LibKind::Parameter
            && e.name != g.name
            && !m.parameters.contains_key(g.name)
        {
            p = Cow::Owned(renamed(p.into_owned(), g.name, &e.name));
        }
    }
    p
}

/// `p` with `now` wherever it names field or parameter `was`.
fn renamed(mut p: Value, was: &str, now: &str) -> Value {
    let swap = |v: Option<&mut Value>| {
        if let Some(v) = v.filter(|v| v.as_str() == Some(was)) {
            *v = Value::String(now.to_string());
        }
    };
    swap(p.get_mut("label"));
    for key in ["values", "params"] {
        if let Some(values) = p.get_mut(key).and_then(Value::as_object_mut)
            && let Some(v) = values.remove(was)
        {
            values.insert(now.to_string(), v);
        }
    }
    for (list, key) in [("fields", "name"), ("filters", "field"), ("sort", "field"), ("parts", "parameter")] {
        for v in p.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten() {
            if v.is_object() {
                // A calculated field is called what it is called.
                if v.get("formula").is_none_or(Value::is_null) {
                    swap(v.get_mut(key));
                }
            } else {
                swap(Some(v));
            }
        }
    }
    p
}

/// Why category `cat` can't have `name`, one of these, where the project has a parameter of another sort under the name.
pub(crate) fn in_the_way(m: &Model, cat: &str, name: &str) -> Option<String> {
    let g = ALL.iter().find(|g| g.name == name && g.categories.contains(&cat))?;
    let p = m.parameters.get(name).filter(|p| p.scope != g.scope || p.kind != ParameterKind::Text)?;
    let whose = if g.scope == Scope::Type { "types" } else { "elements" };
    (!p.categories.iter().any(|c| c == cat))
        .then(|| format!("the project has a parameter `{name}` that isn't text of the {whose}; rename it first"))
}

/// Make parameter `name`, one of these, for a type or an element of `cat` about to be given its first value; one the project
/// made for itself under the name is that one, for this category too.
pub(crate) fn declare(m: &mut Model, cat: &str, name: &str) -> Result<(), String> {
    let Some(g) = ALL.iter().find(|g| g.name == name) else { return Ok(()) };
    if let Some(why) = in_the_way(m, cat, name) {
        return Err(why);
    }
    if let Some(p) = m.parameters.get_mut(name) {
        p.categories.push(cat.to_string());
        p.categories.sort();
        return Ok(());
    }
    let p = g.parameter(m);
    make(m, name, g.guid, p)
}

/// Add parameter `p` as `name`, under the GUID it has in every project.
pub(crate) fn make(m: &mut Model, name: &str, guid: Guid, p: ProjectParameter) -> Result<(), String> {
    if m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS {
        return Err("the project has as many parameters as it holds".into());
    }
    m.parameters.insert(name.into(), p);
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: name.into(), guid })
}

/// Which of these `params`, values `ids` are about to be given, need making first: each with the category it is for. What an
/// element's own family has under the name is the family's.
pub(crate) fn asked<'a>(m: &'a Model, ids: &[Id], params: &Value) -> Vec<(&'a str, &'static str)> {
    let given: Vec<&'static Given> = ALL.iter().copied().filter(|g| params.get(g.name).is_some_and(|v| !v.is_null())).collect();
    let mut out = Vec::new();
    if given.is_empty() {
        return out;
    }
    for e in ids.iter().filter_map(|id| m.elements.get(*id)) {
        let cat: &str = m.parameter_category(e);
        for g in given.iter().filter(|g| g.scope == Scope::Instance) {
            let familys = |e: &Element| m.family_of(e).is_some_and(|f| f.parameters.iter().any(|p| p.name == g.name));
            if !out.contains(&(cat, g.name)) && unset(m, cat, g.name) && !familys(e) {
                out.push((cat, g.name));
            }
        }
    }
    out
}
