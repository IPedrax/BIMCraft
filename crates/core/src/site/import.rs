//! Create from Import: a toposolid from a survey, a points file's (CSV or text) or a placed drawing's points, contours and
//! breaklines, through the terrain surface ([`crate::site::surface`]) ([the site](../../../../docs/areas/site.md#create-from-import)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Id, Model};
use crate::site::surface::Line;

/// The most bytes of a points file read, and the most points it gives.
pub const MAX_FILE: u64 = 64 << 20;
pub const MAX_FILE_POINTS: usize = 4 * crate::triangulation::MAX_CORNERS;

/// What a points file's columns are, in order: x, y and z (`xyz`), y, x and z (`yxz`), or a surveyor's point number first,
/// then northing, easting, elevation and a description (`pnezd`) or easting before northing (`penzd`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Xyz,
    Yxz,
    Pnezd,
    Penzd,
}

impl Order {
    /// The order named `name` (`xyz`, `yxz`, `pnezd` or `penzd`).
    pub fn named(name: &str) -> Option<Order> {
        match name.to_ascii_lowercase().as_str() {
            "xyz" => Some(Order::Xyz),
            "yxz" => Some(Order::Yxz),
            "pnezd" => Some(Order::Pnezd),
            "penzd" => Some(Order::Penzd),
            _ => None,
        }
    }
}

/// The points `text` (a points file) gives, each [x, y, z] in its own units times `scale`, in `order`.
#[allow(clippy::todo)]
pub fn parse_points(text: &str, order: Order, scale: f64) -> Result<Vec<[f64; 3]>, String> {
    todo!("{} {order:?} {scale}", text.len())
}

/// What placed drawing `import` (a `cadimport`) gives a terrain, in the project's mm: its points with an elevation, and its
/// lines with one (contours and breaklines), of `layers` only when any are named.
#[allow(clippy::todo)]
pub fn cad_data(m: &Model, import: Id, layers: &[String]) -> Result<(Vec<[f64; 3]>, Vec<Line>), String> {
    todo!("{} {import} {}", m.name, layers.len())
}

/// `toposolid_import`: a toposolid from a points file or a placed drawing.
#[allow(clippy::todo)]
pub fn toposolid_import(s: &mut Session, p: &Value) -> Result<Value, String> {
    todo!("{} {}", s.model.name, json!(p))
}
