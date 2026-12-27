//! The `network` command's graph: the routing graph of one carrier ([`crate::routing::graph`]), pipes' unless a query names
//! another. Its types are the graph's, so a caller of `network` reads what it always did.

pub use crate::routing::graph::{Edge, Group, Joint, MAX_CELLS, MAX_POINTS, MAX_TOLERANCE, Network, Node, TOLERANCE, Warning};

use crate::ids::Guid;
use crate::model::Model;
use crate::routing::Carrier;

/// The network of the model's runs of `carrier` and its connectors of that carrier: of `system`'s runs only (and what they
/// join), of `level`'s elements only, as asked; points within `tolerance` mm are one node.
pub fn network(m: &Model, carrier: Carrier, system: Option<&str>, level: Option<Guid>, tolerance: f64) -> Result<Network, String> {
    crate::routing::graph::graph(m, carrier, system, level, tolerance)
}
