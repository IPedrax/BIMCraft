//! Automatic building dimension chains (`AutoDimension::BuildingChain`): after a command changes a level's
//! walls, openings or rooms, or any project grid (axes belong to no level, so they can move every level's chains),
//! its building dimension plan is replanned and each automatic chain keeps its references and placement in step,
//! in the same undo step and without ever failing the command.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::commands::building_plan::{self, Analysis, ModelCache, Options};
use crate::engine::Session;
use crate::ids::Changed;
use crate::model::{AutoDimension, Element, Guid, Id, Model};

/// What a replanned chain gives its dimension: references, place, kind and orientation.
type Update = (Id, Vec<crate::model::Reference>, crate::geom::P2, crate::model::DimKind, Option<crate::model::Orient>);

/// Replans automatic building-chain dimensions on the levels a command changed. Best-effort: a refusal or
/// a disappearing chain leaves the dimension as it was; locked or equal dimensions are never moved.
pub(crate) fn keep(s: &mut Session, before: &Arc<Model>, _verified: bool) {
    let (auto_dims, relevant) = {
        let model: &Model = &s.model;
        let mut auto_dims: Vec<(Id, Guid, String)> = model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Dimension(d) => match &d.auto {
                    Some(AutoDimension::BuildingChain { level, key }) => Some((*id, *level, key.clone())),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if auto_dims.is_empty() {
            return;
        }
        auto_dims.sort_by_key(|(id, _, _)| *id);
        let changed = model.changed_since(before);
        let all = matches!(changed, Changed::All);
        let changed_ids: BTreeSet<Id> = match changed {
            Changed::Ids(ids) => ids,
            Changed::All => BTreeSet::new(),
        };
        let levels: BTreeSet<Guid> = auto_dims.iter().map(|(_, level, _)| *level).collect();
        let mut relevant: BTreeSet<Guid> = BTreeSet::new();
        // A grid belongs to no level: any added, removed or changed grid replans every level with automatic chains.
        let grid_changed = changed_ids.iter().any(|id| {
            matches!(model.elements.get(*id), Some(Element::Grid(_))) || matches!(before.elements.get(*id), Some(Element::Grid(_)))
        });
        if all || grid_changed {
            relevant.extend(levels);
        } else {
            for level in levels {
                let level_id_now = model.elements.id(level);
                let level_id_before = before.elements.id(level);
                let mut rel =
                    level_id_now.is_some_and(|id| changed_ids.contains(&id)) || level_id_before.is_some_and(|id| changed_ids.contains(&id));
                if !rel {
                    for id in &changed_ids {
                        let hit = |m: &Model| {
                            m.elements.get(*id).is_some_and(|e| {
                                matches!(e, Element::Wall(_) | Element::Door(_) | Element::Window(_) | Element::Room(_))
                                    && m.level_of(e) == Some(level)
                            })
                        };
                        if hit(model) || hit(before) {
                            rel = true;
                            break;
                        }
                    }
                }
                if rel {
                    relevant.insert(level);
                }
            }
        }
        (auto_dims, relevant)
    };
    if relevant.is_empty() {
        return;
    }
    let updates: Vec<Update> = {
        let model: &Model = &s.model;
        let active: Vec<(Id, Guid, String)> = auto_dims
            .into_iter()
            .filter(|(id, level, _)| {
                relevant.contains(level)
                    && matches!(
                        model.elements.get(*id),
                        Some(Element::Dimension(d)) if !d.equal && d.locked.is_empty()
                    )
            })
            .collect();
        if active.is_empty() {
            return;
        }
        let cache = ModelCache::new(model);
        let mut analyses: BTreeMap<Guid, Analysis> = BTreeMap::new();
        let options = Options { layers: true, openings: true, offsets: true, overall: true, axes: true };
        let mut updates = Vec::new();
        for (dim_id, level, key) in active {
            let Some(Element::Dimension(d)) = model.elements.get(dim_id) else { continue };
            let analysis = analyses.entry(level).or_insert_with(|| building_plan::analyze(model, level));
            let plan = building_plan::plan_with(model, analysis, &cache, &options, Some(dim_id));
            #[cfg(test)]
            if key.starts_with("axis:") {
                let chains: Vec<_> =
                    plan.chains.iter().filter(|c| c.group == "axes").map(|c| (c.key.clone(), c.ok, c.at, c.values.clone())).collect();
                eprintln!("KEEP dim={dim_id} key={key} before={:?} chains={chains:?}", d.at);
            }
            let Some(chain) = plan.chains.iter().find(|c| c.key == key) else { continue };
            if !chain.ok || chain.refs.len() < 2 {
                continue;
            }
            let Some(at) = chain.at else { continue };
            if d.refs == chain.refs && d.at == at && d.kind == chain.kind && d.orient == chain.orient {
                continue;
            }
            updates.push((dim_id, chain.refs.clone(), at, chain.kind, chain.orient));
        }
        updates
    };
    if updates.is_empty() {
        return;
    }
    let m = s.model_mut();
    for (dim_id, refs, at, kind, orient) in updates {
        if let Some(Element::Dimension(d)) = m.elements.get_mut(dim_id) {
            d.refs = refs;
            d.at = at;
            d.kind = kind;
            d.orient = orient;
        }
    }
}
