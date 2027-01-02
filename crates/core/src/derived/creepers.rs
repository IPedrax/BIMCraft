//! Each creeper's leaves ([`crate::site::creeper`]), worked out once and kept until the creeper or its type changes: a plan, a
//! section and a 3D view drawn again, or an edit of anything else, find them here. The model's copies share what is kept.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ids::{Id, Revision};
use crate::model::{Element, Model};
use crate::site::creeper::{Leaf, leaves};

/// The most creepers whose leaves are kept with a model's copies; past that they are let go, all at once.
const CREEPERS: usize = 256;

/// What of its type a creeper's leaves are made of, to the bit: its density, its leaves' size and its seed.
type Made = [u64; 3];

/// The leaves kept, by creeper. They lie in the plane's own coordinates, so the creeper's own revision and [`Made`] are all they
/// are made of: its level moved, its type's material changed, or another type edited, leaves them as they are.
pub(super) type Kept = HashMap<Id, ((Revision, Made), Arc<Vec<Leaf>>)>;

impl Model {
    /// [`leaves`] of creeper `id`, kept until it or its type's leaves change; none of what is no creeper.
    pub(crate) fn creeper_leaves(&self, id: Id) -> Arc<Vec<Leaf>> {
        let Some(Element::Creeper(x)) = self.elements.get(id) else { return Arc::default() };
        let Some(t) = x.kind(self) else { return Arc::default() };
        let Some(revision) = self.elements.revision(id) else { return Arc::new(leaves(x, t)) };
        let now = (revision, [t.density.to_bits(), t.leaf_size.to_bits(), t.seed]);
        if let Ok(kept) = self.derived.creepers.lock()
            && let Some((was, found)) = kept.get(&id)
            && *was == now
        {
            return Arc::clone(found);
        }
        let made = Arc::new(leaves(x, t));
        if let Ok(mut kept) = self.derived.creepers.lock() {
            if kept.len() >= CREEPERS && !kept.contains_key(&id) {
                kept.clear();
            }
            kept.insert(id, (now, Arc::clone(&made)));
        }
        made
    }
}
