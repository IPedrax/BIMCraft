//! Parts of building elements, a wall, a floor, a roof, a ceiling or a component taken apart into pieces
//! that are elements of their own, one for each layer of its type (or one for all of it), each with what it is made of.
//! For the recording of historic buildings, where a wall is its plaster and its masonry, and each is described and measured on
//! its own.
//!
//! A part holds a recipe, never a shape: the element it is a part of (its `host`, by GUID) and what of it (`source`: a layer
//! of its type, by the layer's GUID, or all of it). Everything else is worked out from the host as it stands, each time it
//! is asked for, so nothing stored goes stale when the host or its type changes. When the recipe no longer applies (the host's
//! type was swapped, or lost the layer), the part is in conflict ([`Model::part_quantities`]): it stays in the model with what
//! was said of it, and says what to fix.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{Element, Guid, Id, Model};
use crate::takeoff::layers_of;

pub(crate) mod commands;
mod solid;
mod state;

pub(crate) use state::{json, settle_layers};

/// What of its host a part is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// All of it: a host whose type has no layers, or a component.
    #[default]
    Whole,
    /// One layer of its type, by the layer's GUID (`Layer::guid`): the part follows the layer's thickness, material and place.
    Layer(Guid),
}

impl Source {
    pub fn is_whole(&self) -> bool {
        *self == Source::Whole
    }
}

/// The most parts one element has: the layers of its type, and those in conflict that were of the types it had before.
pub const MAX_PARTS: usize = 1024;

/// A part of a building element.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildingPart {
    /// The element it is a part of ([`refusal`] says which may be one). It goes when its host does.
    pub host: Guid,
    /// What of its host it is.
    #[serde(default, skip_serializing_if = "Source::is_whole")]
    pub source: Source,
    /// What it is made of, where that isn't its layer's material: one of the library's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// Left out of what is counted, it stays in the model, to be brought back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub excluded: bool,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

impl BuildingPart {
    /// A part of `host`, of `source` of it, with nothing else said.
    pub fn new(host: Guid, source: Source) -> BuildingPart {
        BuildingPart { host, source, material: None, excluded: false, params: BTreeMap::new() }
    }
}

/// Why element `id` can't have parts; none for one that can: a wall, a floor, a roof, a ceiling or a component that is an
/// element of its own, neither made again from another (a curtain wall's panel, a shared nested instance) nor placed again
/// from a group's type, which would drop its parts and what was said of them.
pub fn refusal(m: &Model, id: Id) -> Option<String> {
    let Some(e) = m.elements.get(id) else { return Some(format!("there is no element {id}")) };
    let kind = e.category();
    match e {
        Element::Wall(w) if w.panel_of.is_some() => Some(format!("wall {id} stands in a curtain wall's panel, so it has no parts")),
        Element::Nested(n) => Some(format!("element {id} is part of component {}, so it has no parts of its own", m.shown(n.host))),
        Element::Wall(_) | Element::Floor(_) | Element::Roof(_) | Element::Ceiling(_) | Element::Component(_) if kind != "hardscape" => {
            let group = crate::groups::group_of(m, id)?;
            Some(format!("{kind} {id} can't have parts in group {group}, which places its members again without them"))
        }
        _ => Some(format!("{kind} {id} has no parts; a wall, a floor, a roof, a ceiling or a component has")),
    }
}

/// The parts element `host` has, and those it lacks: one for each layer of its type that has some thickness, or one of all of
/// it where its type has no layers, or it is a component. An error for an element that has none to make, or that has a part of
/// all of it, not excluded, where its layers' would stand.
pub fn missing(m: &Model, host: Id) -> Result<(Vec<Id>, Vec<BuildingPart>), String> {
    if let Some(why) = refusal(m, host) {
        return Err(why);
    }
    let Some(e) = m.elements.get(host) else { return Err(format!("there is no element {host}")) };
    if m.curtain_refusal(host).is_some() {
        return Err(format!("wall {host} is a curtain wall: its panels and mullions are drawn, and it has no layers to be parts of"));
    }
    let guid = m.guid(host);
    let layers = layers_of(m, e).map_or(&[][..], |(_, _, l)| l);
    if layers.iter().any(|l| l.thickness > 0.0 && unnamed(l.guid)) {
        return Err(format!(
            "{} {host}'s own layers have no `guid`, by which a part follows its layer: give each one with `floor_composition`",
            e.category()
        ));
    }
    let mut wanted: Vec<BuildingPart> =
        layers.iter().filter(|l| l.thickness > 0.0).map(|l| BuildingPart::new(guid, Source::Layer(l.guid))).collect();
    if wanted.is_empty() {
        wanted.push(BuildingPart::new(guid, Source::Whole));
    }
    let part = |id: Id| if let Some(Element::Part(p)) = m.elements.get(id) { Some(p) } else { None };
    let has = m.parts_of(host);
    let by_layer = wanted.iter().any(|w| !w.source.is_whole());
    if let Some(whole) = has.iter().find(|id| by_layer && part(**id).is_some_and(|p| p.source.is_whole() && !p.excluded)) {
        return Err(format!(
            "{} {host} has a part of all of it, part {whole}, where its layers' parts would stand: exclude or delete that one first",
            e.category()
        ));
    }
    wanted.retain(|w| !has.iter().any(|id| part(*id).is_some_and(|p| p.source == w.source)));
    Ok((has, wanted))
}

/// Whether `guid` tells no layer from another: a floor's own layers of a phase may have been given without.
pub(crate) fn unnamed(guid: Guid) -> bool {
    guid.is_nil() || guid.pending().is_some()
}

/// What [`Model::check`] asks of part `id`, `p`. Whether its recipe still applies to its host is no rule: that is a conflict,
/// which the part reports and the model lives with.
pub(crate) fn check(m: &Model, who: &str, id: Id, p: &BuildingPart) -> Result<(), String> {
    let host = m.elements.id(p.host).ok_or_else(|| format!("{who}: its host {} doesn't exist", m.shown(p.host)))?;
    if let Some(why) = refusal(m, host) {
        let fix = crate::groups::group_of(m, host).map_or("", |_| ": delete its parts, or leave it out of the group");
        return Err(format!("{who}: {why}{fix}"));
    }
    if let Source::Layer(g) = p.source
        && unnamed(g)
    {
        return Err(format!("{who}: `source` names a layer by its GUID, not {g}"));
    }
    if let Some(name) = &p.material {
        if name.trim().is_empty() {
            return Err(format!("{who}: a material has a name; leave `material` out to take its layer's"));
        }
        if !m.materials.contains_key(name) {
            return Err(format!("{who}: material `{name}` isn't in the library; add it with `material`"));
        }
    }
    let kind = m.elements.get(host).map_or("element", Element::category);
    let lookup = m.lookup();
    let parts =
        || lookup.referrers(&p.host).filter_map(|o| if let Some(Element::Part(x)) = m.elements.get(o) { Some((o, x)) } else { None });
    // Each is held to the others, so there are only so many.
    if parts().nth(MAX_PARTS).is_some() {
        return Err(format!("{kind} {host} has more than {MAX_PARTS} parts; delete those in conflict"));
    }
    // One part for each thing: two of the same would be counted twice. Said the same whichever of the two is asked.
    let twin = parts().filter(|(o, x)| *o != id && x.source == p.source).map(|(o, _)| o).min();
    if let Some(other) = twin {
        let (first, second) = (id.min(other), id.max(other));
        return Err(format!("part {first}: part {second} is that of {kind} {host} too; delete one of them"));
    }
    Ok(())
}
