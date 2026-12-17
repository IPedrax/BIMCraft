//! Sub-Divide and a toposolid's Edit Boundary: a sub-division sketched on a toposolid, and a toposolid's or a
//! sub-division's outline drawn again ([the site](../../../../docs/areas/site.md#sub-divisions)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::Id;

/// `subdivide`: a sub-division of a toposolid, sketched or given as a boundary.
#[allow(clippy::todo)]
pub fn subdivide(s: &mut Session, p: &Value) -> Result<Value, String> {
    todo!("{} {}", s.model.name, json!(p))
}

/// Toposolid `id`'s outline made `ring` (simple, counter-clockwise), as `edit_boundary` asks: a sub-division's is only that;
/// a toposolid's keeps the points of its shape that `ring` holds, and its top's height at each of `ring`'s corners.
#[allow(clippy::todo)]
pub fn edit_boundary(s: &mut Session, id: Id, ring: Vec<P2>) -> Result<Value, String> {
    todo!("{} {id} {}", s.model.name, ring.len())
}
