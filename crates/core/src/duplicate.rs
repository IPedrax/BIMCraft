//! What a duplicate of a view takes along (`duplicate_view`'s `include`): its dimensions, its tags, the rest of its
//! annotation, its elements' own graphic overrides, the elements hidden one by one, and its view settings
//! ([views and graphics](../../../docs/areas/views-and-graphics.md#duplicating-a-view)).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::graphics::{Graphics, Override};
use crate::model::{Element, Guid};

/// What is taken along, each true or false.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Include {
    pub dimensions: bool,
    pub tags: bool,
    /// The annotation that is neither: notes, detail lines and groups, filled regions, symbols, spots, pictures, tables.
    pub annotations: bool,
    /// The overrides the view gives elements one by one, and its Linework.
    pub overrides: bool,
    /// The elements the view hides one by one.
    pub hidden: bool,
    /// Everything else a view is set to: its template, categories, filters, phase, scale, detail level, view range, crop,
    /// underlay and display. Without them the copy is set as a new view is.
    pub settings: bool,
}

impl Include {
    pub const ALL: Include = Include { dimensions: true, tags: true, annotations: true, overrides: true, hidden: true, settings: true };
    /// The keys `include` takes, in the order of the fields.
    pub const KEYS: [&str; 6] = ["dimensions", "tags", "annotations", "overrides", "hidden", "settings"];

    /// What a duplicate takes when nothing more is said: all of the view but its annotation, and that too where `annotated`.
    pub fn plain(annotated: bool) -> Include {
        Include { dimensions: annotated, tags: annotated, annotations: annotated, ..Include::ALL }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut bool> {
        match key {
            "dimensions" => Some(&mut self.dimensions),
            "tags" => Some(&mut self.tags),
            "annotations" => Some(&mut self.annotations),
            "overrides" => Some(&mut self.overrides),
            "hidden" => Some(&mut self.hidden),
            "settings" => Some(&mut self.settings),
            _ => None,
        }
    }

    /// As `v` says, `{dimensions?, tags?, …}`, over what `self` takes: what it doesn't name stays.
    pub fn read(mut self, v: &Value) -> Result<Include, String> {
        let keys = Include::KEYS.join(", ");
        let Some(o) = v.as_object() else { return Err(format!("`include` is {{{keys}}}, each true or false, not {v}")) };
        for (k, v) in o {
            match (self.get_mut(k), v.as_bool()) {
                (Some(slot), Some(on)) => *slot = on,
                (Some(_), None) => return Err(format!("`include`: `{k}` is true or false, not {v}")),
                (None, _) => return Err(format!("`include` has no `{k}`; it takes {keys}")),
            }
        }
        Ok(self)
    }

    /// Whether annotation `e` is of a kind taken.
    fn takes(&self, e: &Element) -> bool {
        match e {
            Element::Dimension(_) | Element::Dimension3D(_) => self.dimensions,
            Element::Tag(_) => self.tags,
            _ => self.annotations,
        }
    }

    /// Of `notes`, a view's annotation, those taken, and how many of a kind asked for stay behind because what they are of
    /// does: a dimension between detail lines not copied. A detail group is copied whole, whatever its members are.
    pub fn of(&self, notes: Vec<(Guid, Element)>) -> (Vec<(Guid, Element)>, usize) {
        let members = |e: &Element| crate::groups::instance(e).map(|i| i.members.iter().map(|s| s.element).collect::<Vec<_>>());
        let held: BTreeMap<Guid, bool> =
            notes.iter().filter_map(|(_, e)| members(e)).flatten().map(|member| (member, self.annotations)).collect();
        let mut taken: BTreeSet<Guid> =
            notes.iter().filter(|(g, e)| held.get(g).copied().unwrap_or_else(|| self.takes(e))).map(|(g, _)| *g).collect();
        let asked = taken.len();
        let here: BTreeSet<Guid> = notes.iter().map(|(g, _)| *g).collect();
        // One left behind may leave another: a tag of a cloud, a group of a member.
        loop {
            let lost: Vec<Guid> = notes
                .iter()
                .filter(|(g, e)| taken.contains(g) && e.refs().iter().any(|r| here.contains(r) && !taken.contains(r)))
                .map(|(g, _)| *g)
                .collect();
            if lost.is_empty() {
                break;
            }
            for g in lost {
                taken.remove(&g);
            }
        }
        let left = asked - taken.len();
        (notes.into_iter().filter(|(g, _)| taken.contains(g)).collect(), left)
    }

    /// What the copy's graphics are of the view's, `g`.
    pub fn graphics(&self, g: &Graphics) -> Graphics {
        let mut new = if self.settings { g.clone() } else { Graphics::default() };
        new.linework = if self.overrides { g.linework.clone() } else { Vec::new() };
        new.elements = (g.elements.iter())
            .map(|(id, o)| {
                let kept = if self.overrides { o.clone() } else { Override::default() };
                (*id, Override { hidden: o.hidden && self.hidden, ..kept })
            })
            .filter(|(_, o)| !o.is_empty())
            .collect();
        new
    }
}

/// What a copied view's graphics `g` say of the source's own annotation, `notes`, said of the copies instead (`copy_of`):
/// what wasn't copied isn't in the copy, so nothing is said of it.
pub(crate) fn follow_copies(g: &mut Graphics, notes: &BTreeSet<Guid>, copy_of: &BTreeMap<Guid, Guid>) {
    if !g.elements.keys().any(|k| notes.contains(k)) {
        return;
    }
    g.elements = std::mem::take(&mut g.elements)
        .into_iter()
        .filter_map(|(k, o)| match copy_of.get(&k) {
            Some(copy) => Some((*copy, o)),
            None => (!notes.contains(&k)).then_some((k, o)),
        })
        .collect();
}
