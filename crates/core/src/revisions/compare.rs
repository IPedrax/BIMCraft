//! Compare model snapshots and propose project revision clouds for the differences.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hasher};

use serde_json::{Value, json};

use crate::graphics;
use crate::model::{Element, Guid, Id, MAX_COORD, Model};
use crate::view3d::{layered_with_at, solids_among_cancellable, strokes_of_element};

type Bounds = [[f64; 3]; 2];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    Added,
    Modified,
    Removed,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub kind: ChangeKind,
    pub guid: Guid,
    /// The current id, or the baseline id for a removed element.
    pub id: Id,
    pub category: String,
    pub before: Option<[[f64; 3]; 2]>,
    pub after: Option<[[f64; 3]; 2]>,
}

impl Change {
    /// World-space bounds of both states, padded on any flat axis for a free cloud.
    pub fn region(&self) -> Option<[[f64; 3]; 2]> {
        let [mut lo, mut hi] = [self.before, self.after].into_iter().flatten().reduce(union)?;
        if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] < -MAX_COORD || hi[i] > MAX_COORD || lo[i] > hi[i]) {
            return None;
        }
        for i in 0..3 {
            if lo[i] == hi[i] {
                lo[i] = (lo[i] - 0.5).max(-MAX_COORD);
                hi[i] = (hi[i] + 0.5).min(MAX_COORD);
            }
        }
        Some([lo, hi])
    }

    /// `revision_cloud` parameters. A new element follows its geometry, and a free cloud retains the extent of a change.
    pub fn cloud(&self, revision: Guid) -> Option<Value> {
        match self.kind {
            ChangeKind::Added => Some(json!({"revision": revision, "hosts": [self.guid]})),
            ChangeKind::Modified | ChangeKind::Removed => Some(json!({"revision": revision, "region": self.region()?})),
        }
    }
}

/// A single free `revision_cloud` covering all selected changes, when each has usable bounds.
pub fn combined_cloud(changes: &[&Change], revision: Guid) -> Option<Value> {
    Some(json!({"revision": revision, "region": combined_region(changes)?}))
}

/// The previous and current extents of all selected changes, if each has usable geometry.
pub fn combined_region(changes: &[&Change]) -> Option<Bounds> {
    let (first, rest) = changes.split_first()?;
    rest.iter().try_fold(first.region()?, |bounds, change| Some(union(bounds, change.region()?)))
}

fn union([a, b]: Bounds, [c, d]: Bounds) -> Bounds {
    [std::array::from_fn(|i| a[i].min(c[i])), std::array::from_fn(|i| b[i].max(d[i]))]
}

#[derive(Default)]
struct Geometry {
    bounds: Option<Bounds>,
    signature: u64,
}

impl Geometry {
    fn add(&mut self, points: impl IntoIterator<Item = [f64; 3]>) {
        let mut hash = DefaultHasher::new();
        for p in points.into_iter().filter(|p| p.iter().all(|v| v.is_finite())) {
            self.bounds = Some(self.bounds.map_or([p, p], |bounds| union(bounds, [p, p])));
            for v in p {
                hash.write_u64(if v == 0.0 { 0 } else { v.to_bits() });
            }
        }
        // A host can have several pieces. Their order may change with the ids of its dependents.
        self.signature = self.signature.wrapping_add(hash.finish());
    }
}

type Elements<'a> = BTreeMap<Guid, (Id, &'a Element, &'static str)>;

fn elements(model: &Model) -> Elements<'_> {
    model
        .elements
        .iter()
        .filter_map(|(&id, element)| {
            let category = graphics::category_of(model, element);
            graphics::is_model(category).then(|| (model.guid(id), (id, element, category)))
        })
        .collect()
}

fn geometry(model: &Model, elements: &Elements<'_>) -> BTreeMap<Id, Geometry> {
    let mut geometry = BTreeMap::<Id, Geometry>::new();
    if elements.is_empty() {
        return geometry;
    }
    // Generate the solids against the entire model without the active view's visibility and phase filters.
    let ids = elements.values().map(|(id, _, _)| *id).collect();
    for solid in solids_among_cancellable(model, Some(&ids), &|| false).into_iter().flatten() {
        let shape = geometry.entry(solid.owner()).or_default();
        for (piece, _) in layered_with_at(model, solid, None) {
            shape.add(piece.corners());
        }
    }
    for &(id, element, _) in elements.values() {
        match element {
            Element::Shaft(shaft) => {
                let (lo, hi) = model.span(shaft.level, shaft.base_offset, shaft.top_level, shaft.height);
                geometry.entry(id).or_default().add(shaft.boundary.iter().flat_map(|p| [[p.0, p.1, lo], [p.0, p.1, hi]]));
            }
            Element::Component(_) | Element::Door(_) | Element::Window(_) => {
                let mut strokes = Vec::new();
                strokes_of_element(model, id, element, &mut strokes);
                for stroke in strokes {
                    geometry.entry(id).or_default().add(stroke.ends);
                }
            }
            _ => {}
        }
    }
    geometry
}

/// Added, modified and removed model elements by GUID, including geometry changed through a type or host.
pub fn changes(before: &Model, after: &Model) -> Vec<Change> {
    if std::ptr::eq(before, after) {
        return Vec::new();
    }
    let (old, new) = (elements(before), elements(after));
    let (was, now) = (geometry(before, &old), geometry(after, &new));
    let guids: BTreeSet<_> = old.keys().chain(new.keys()).copied().collect();
    guids
        .into_iter()
        .filter_map(|guid| {
            let a = old.get(&guid);
            let b = new.get(&guid);
            let before = a.and_then(|(id, _, _)| was.get(id));
            let after = b.and_then(|(id, _, _)| now.get(id));
            let bounds_before = before.and_then(|g| g.bounds);
            let bounds_after = after.and_then(|g| g.bounds);
            let kind = match (a, b) {
                (None, Some(_)) => ChangeKind::Added,
                (Some(_), None) => ChangeKind::Removed,
                (Some((_, e, category)), Some((_, f, next_category)))
                    if e != f
                        || category != next_category
                        || bounds_before != bounds_after
                        || before.map(|g| g.signature) != after.map(|g| g.signature) =>
                {
                    ChangeKind::Modified
                }
                _ => return None,
            };
            let &(id, _, category) = b.or(a)?;
            Some(Change { kind, guid, id, category: category.into(), before: bounds_before, after: bounds_after })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::revision_tests::{cloud, id_of, read, run};

    fn wall(s: &mut Session, y: f64) -> Id {
        run(s, "wall", json!({"points": [[0.0, y], [4000.0, y]]}))["ids"][0].as_u64().unwrap()
    }

    #[test]
    fn proposals_cover_added_moved_and_removed_elements() {
        let mut s = Session::new();
        let moved = wall(&mut s, 0.0);
        let removed = wall(&mut s, 6000.0);
        let before = read(&s.model);
        run(&mut s, "move", json!({"ids": [moved], "by": [0, -1800, 0]}));
        run(&mut s, "delete", json!({"id": removed}));
        let added = wall(&mut s, 12000.0);
        run(&mut s, "revision", json!({"description": "Review"}));
        let revision = s.model.revisions[0].guid;

        let found = changes(&before, &s.model);
        assert_eq!(found.len(), 3);
        assert!(found.windows(2).all(|pair| pair[0].guid < pair[1].guid));
        let at = |id| found.iter().find(|c| c.id == id).unwrap();
        let addition = at(added);
        let modification = at(moved);
        let removal = at(removed);
        assert_eq!(addition.kind, ChangeKind::Added);
        assert_eq!(addition.before, None);
        assert_eq!(addition.cloud(revision), Some(json!({"revision": revision, "hosts": [s.model.guid(added)]})));
        assert_eq!(modification.kind, ChangeKind::Modified);
        assert_eq!(modification.category, "wall");
        let [new_lo, new_hi] = modification.after.unwrap();
        let [old_lo, old_hi] = modification.before.unwrap();
        assert!((old_lo[1] - new_lo[1] - 1800.0).abs() < 1e-6);
        assert_eq!(modification.region(), Some([new_lo, old_hi]));
        assert_eq!(removal.kind, ChangeKind::Removed);
        assert_eq!(removal.guid, before.guid(removed));
        assert_eq!(removal.after, None);
        assert_eq!(removal.region(), removal.before);

        let [_, added_hi] = addition.after.unwrap();
        assert_eq!(new_hi[0], added_hi[0]);
        let region = [new_lo, added_hi];
        let params = combined_cloud(&[removal, addition, modification], revision).unwrap();
        assert_eq!(params, json!({"revision": revision, "region": region}));
        assert!(combined_cloud(&[], revision).is_none());
        let unbounded = Change { after: None, ..addition.clone() };
        assert!(combined_cloud(&[removal, &unbounded], revision).is_none());
        for change in found {
            let id = id_of(&run(&mut s, "revision_cloud", change.cloud(revision).unwrap()));
            let cloud = s.model.project_cloud(id).unwrap();
            if change.kind == ChangeKind::Added {
                assert_eq!(cloud.hosts, [change.guid]);
            } else {
                assert_eq!(cloud.region, change.region());
            }
        }
        let id = id_of(&run(&mut s, "revision_cloud", params));
        assert_eq!(s.model.project_cloud(id).unwrap().region, Some(region));
    }

    #[test]
    fn dependent_wall_geometry_changes_when_a_window_moves_within_its_bounds() {
        let mut s = Session::new();
        let host = wall(&mut s, 0.0);
        let window = id_of(&run(&mut s, "window", json!({"at": [2000, 0]})));
        let before = s.model.clone();
        run(&mut s, "move", json!({"ids": [window], "by": [400, 0, 0]}));
        assert_eq!(before.elements.get(host), s.model.elements.get(host));

        let found = changes(&before, &s.model);
        let host = found.iter().find(|change| change.id == host).unwrap();
        assert_eq!(host.kind, ChangeKind::Modified);
        assert!(host.before.is_some());
        assert_eq!(host.before, host.after);
    }

    #[test]
    fn clouds_views_and_revision_settings_do_not_propose_more_clouds() {
        let mut s = Session::new();
        let host = wall(&mut s, 0.0);
        let before = s.model.clone();
        let level = s.model.levels()[0].0;
        run(&mut s, "graphics", json!({"view": level, "hide": ["wall"]}));
        run(&mut s, "sheet", json!({"number": "A1", "name": "Review"}));
        run(&mut s, "revision_cloud", json!({"hosts": [host]}));
        run(&mut s, "revision_cloud", json!({"region": [[0, 0, 0], [1000, 1000, 1000]]}));
        cloud(&mut s, json!(level), 0.0, 0.0, json!({}));

        assert!(changes(&before, &s.model).is_empty());
        assert!(changes(&s.model, &before).is_empty());
    }

    #[test]
    fn free_region_pads_flat_bounds_at_the_coordinate_limits() {
        let bounds = [[MAX_COORD, -MAX_COORD, 10.0]; 2];
        let change =
            Change { kind: ChangeKind::Removed, guid: Guid::new(), id: 1, category: "shaft".into(), before: Some(bounds), after: None };
        assert_eq!(change.region(), Some([[MAX_COORD - 0.5, -MAX_COORD, 9.5], [MAX_COORD, -MAX_COORD + 0.5, 10.5]]));
    }
}
