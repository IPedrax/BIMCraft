//! Simplify Toposolid: a toposolid's top kept to a share of its points, those that shape it least let go
//! ([the site](../../../../docs/areas/site.md#simplify)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Model, Shape, Toposolid};

/// Toposolid `t`'s shape with `keep` (0 to 1) of its points: those whose height strays least from the plane fitted through
/// their neighbours are let go first; a point a split line ends at is always kept, and so is every split line.
#[allow(clippy::todo)]
pub fn simplified(m: &Model, t: &Toposolid, keep: f64) -> Result<Shape, String> {
    todo!("{} {} {keep}", m.name, t.name)
}

/// `simplify_toposolid`: `{id, keep}`, the toposolid's points kept to `keep` percent of them.
#[allow(clippy::todo)]
pub fn simplify_toposolid(s: &mut Session, p: &Value) -> Result<Value, String> {
    todo!("{} {}", s.model.name, json!(p))
}
