//! The constrained dimensions kept after a command.

use crate::constraints::{PASSES, constrained, moves, targets};
use crate::engine::Session;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model};

pub(crate) fn keep(s: &mut Session, before: &Model) -> Result<(), String> {
    keep_more(s, before, &[])
}

/// [`keep`], with `also` staying where it is as the command's own changes do: the ends of an equal dimension it spreads.
pub(crate) fn keep_more(s: &mut Session, before: &Model, also: &[Guid]) -> Result<(), String> {
    let lookup = s.model.lookup();
    let dims: Vec<Id> =
        lookup.dimensions().filter(|id| matches!(s.model.elements.get(*id), Some(Element::Dimension(d)) if constrained(d))).collect();
    if dims.is_empty() {
        return Ok(());
    }
    // What the command changed stays; so does what keeping the constraints has moved already.
    let mut stays: Vec<Guid> = match s.model.changed_since(before) {
        crate::ids::Changed::Ids(ids) => ids
            .into_iter()
            .filter(|id| s.model.elements.get(*id).is_some_and(|e| before.elements.get(*id) != Some(e)))
            .filter_map(|id| s.model.elements.guid(id))
            .collect(),
        crate::ids::Changed::All => {
            s.model.elements.with_guids().filter(|(id, _, e)| before.elements.get(*id) != Some(*e)).map(|(_, g, _)| g).collect()
        }
    };
    stays.extend_from_slice(also);
    for _ in 0..PASSES {
        let mut moved = false;
        for &id in &dims {
            let Some(Element::Dimension(d)) = s.model.elements.get(id).cloned() else { continue };
            let held = stays.clone();
            let fixed = |g: Guid| held.contains(&g);
            let by = moves(&s.model, &d, &fixed).map_err(|e| format!("dimension {id}'s constraints can't be kept: {e}"))?;
            let (n, _) = s.model.stations(&d);
            for (g, delta) in by {
                let Some(e) = s.model.elements.id(g) else { continue };
                let v = n * delta;
                super::move_by(s, e, v).map_err(|err| format!("dimension {id}'s constraints can't be kept: {err}"))?;
                stays.push(g);
                moved = true;
            }
        }
        if !moved {
            return Ok(());
        }
    }
    // Still moving after every pass: they pull against each other.
    let unkept = dims.iter().find(|id| {
        matches!(s.model.elements.get(**id), Some(Element::Dimension(d)) if targets(&s.model, d, &|_| false).map_or(true, |t| !t.is_empty()))
    });
    match unkept {
        Some(id) => Err(format!("dimension {id}'s constraints can't be kept with the others: unlock one, or take its equality off")),
        None => Ok(()),
    }
}
