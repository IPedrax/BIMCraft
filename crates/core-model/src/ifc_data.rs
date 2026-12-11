//! What the model stores of IFC, and the GlobalId codec: the project's, site's and building's GlobalIds, the origin an
//! export measures from, and the 22-digit form of a GUID. Writing and reading IFC itself stays in `bimcraft-core`.

use crate::ids::Guid;

/// The property set a project parameter naming none of its own goes in.
pub const PARAMETERS: &str = "Project Parameters";
/// The set a room separator's IFC class is named in.
pub const SEPARATION: &str = "RoomSeparation";

/// Whether a project parameter's values may go in IFC in property set `name`: not one BIMCraft reads into fields of its own, nor
/// its project parameters' own set, which is where a parameter naming no set goes.
pub fn foreign_set(name: &str) -> bool {
    name != PARAMETERS && name != SEPARATION && !name.starts_with("BIMCraft_")
}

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

const DIGITS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";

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
