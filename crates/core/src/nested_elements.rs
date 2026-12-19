//! Shared nested instances as elements of their own (T6b): each component whose family places an
//! instance of a shared nested family (`family/nested.rs`, `Family::shared_instances`) exposes that instance in the project
//! as a [`NestedElement`], which Tab selects inside its host in a plan, schedules list among the components, a tag names,
//! and IFC writes as an element of its own, aggregated into its host's.
//!
//! It stays derived from its host: nothing of it is in a file. After every command and when a file is read,
//! [`Model::sync_nested`] makes one for each shared nested instance of each component, keeps the ones there are, brings
//! what they say of their host up to date and takes away the ones whose instance is gone (and the tags on them). Its GUID is
//! worked out from its host's and the nested instances' (`guid_of`), so a tag or a selection that holds it finds it again
//! after the file is saved and opened; its id, as any element's coming in from a file, may be another then. Its geometry is
//! its host's pieces that say they are its (`Piece::nested`), placed where its host stands: the host draws it in plans,
//! sections and 3D, so it is in every view as before, and it is selected apart only where the view lets it be picked.
//! An instance of a nested family that isn't shared stays part of its host and nothing more.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::family::Piece;
use crate::ids::{Guid, Id};
use crate::model::{Component, Element, Model};

type P3 = [f64; 3];

/// What [`Model::sync_nested`] changes: the nested elements to make, to bring up to date and to take away, and the tags on
/// those taken away.
#[derive(Debug, Default)]
pub struct NestedChanges {
    made: Vec<(Guid, NestedElement)>,
    changed: Vec<(Guid, NestedElement)>,
    stale: Vec<Guid>,
    tags: Vec<Guid>,
}

/// A shared nested instance of component `host`, an element of its own (T6b). `path` names the nested instances from the
/// host's family down to it, by their GUIDs; the rest is worked out from the host and kept up to date by
/// [`Model::sync_nested`]: its family and type, the host's level, and its family's axes in the model (`origin`, `axes`; a
/// mirrored host gives it left-handed ones). Ordinary project saves omit it. Central snapshots and replicas preserve its ID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NestedElement {
    pub host: Guid,
    pub path: Vec<Guid>,
    pub family: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub origin: P3,
    pub axes: [P3; 3],
    /// Its host's phases and design option (`Phase Created`, `Phase Demolished`, `Design Option`), as its own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    /// Its family's plan marks in the model, where its host stands upright and it on a level plane: what a plan picks it by
    /// when its family is of symbols alone.
    #[serde(skip)]
    pub marks: Vec<crate::family::Mark>,
}

/// The GUID of the element shared nested instance `path` of component `host` is: the same for the same two, whatever
/// the element's id, so what holds it finds it after the file is saved and read again.
pub fn guid_of(host: Guid, path: &[Guid]) -> Guid {
    let fold = |g: Guid| {
        let x = g.as_u128();
        (x >> 64) as u64 ^ x as u64
    };
    let seed = path.iter().fold(crate::model::mix(fold(host) ^ 0x7436_6273_6e65_7374), |s, g| crate::model::mix(s ^ fold(*g)));
    Guid::seeded(seed, path.len() as u64)
}

impl NestedChanges {
    /// Only the elements brought up to date in place, none made or taken away: what a Co-Work guest takes of its own
    /// working out, its elements and their ids being the host's.
    pub fn changed_only(self) -> NestedChanges {
        NestedChanges { changed: self.changed, ..NestedChanges::default() }
    }
}

impl Model {
    /// The shared nested instances of component `c` (whose GUID is `host`), as the elements they are, worked out from it, and
    /// the paths of those that can't be worked out now (a shared nested instance's values or place fail, or the nested builds
    /// run out; an empty path where the component's own values or its family's flexing fail, which is all of them): the
    /// elements under those are kept as they are, not taken away.
    pub fn nested_of(&self, host: Guid, c: &Component) -> (Vec<NestedElement>, Vec<Vec<Guid>>) {
        let all = || (Vec::new(), vec![Vec::new()]);
        let Some(f) = self.families.get(&c.family) else { return all() };
        if !f.nested.iter().any(|n| n.family.shared) {
            return (Vec::new(), Vec::new());
        }
        let Ok(values) = f.values(&c.type_name, &c.params) else { return all() };
        let (shared, failed) = f.shared_instances_whole(&values);
        let placed = self.component_placement(c);
        let flip = |p: P3| [p[0], if c.mirrored { -p[1] } else { p[1] }, p[2]];
        let [a, b, z] = placed.axes;
        let turn = |p: P3| -> P3 { std::array::from_fn(|i| p[0] * a[i] + p[1] * b[i] + p[2] * z[i]) };
        let plan = |q: crate::geom::P2| {
            let w = placed.place(flip([q.0, q.1, 0.0]));
            crate::geom::P2(w[0], w[1])
        };
        let params: BTreeMap<String, serde_json::Value> = c
            .params
            .iter()
            .filter(|(k, _)| matches!(k.as_str(), crate::phasing::CREATED | crate::phasing::DEMOLISHED | crate::phasing::OPTION))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let made = shared
            .into_iter()
            .map(|s| NestedElement {
                host,
                origin: placed.place(flip(s.origin)),
                axes: s.axes.map(|v| turn(flip(v))),
                marks: if placed.upright { s.marks.iter().map(|m| m.map(plan)).collect() } else { Vec::new() },
                path: s.path,
                family: s.family,
                type_name: s.type_name,
                level: c.level,
                params: params.clone(),
            })
            .collect();
        (made, failed)
    }

    /// Each component's shared nested instances made elements of their own, as they are now: one made for each that has
    /// none, those there are brought up to date, and those whose instance is gone taken away with the tags on them. Whether
    /// anything changed.
    pub fn sync_nested(&mut self) -> bool {
        match self.nested_changes() {
            Some(c) => {
                self.apply_nested(c);
                true
            }
            None => false,
        }
    }

    /// What [`Model::sync_nested`] would change; none where the elements are as their hosts make them. It reads the model only,
    /// so a command that changed nothing of it isn't made to look as if it had.
    pub fn nested_changes(&self) -> Option<NestedChanges> {
        self.nested_changes_since(None)
    }

    /// [`Model::nested_changes`] after a command that made this model of `before`: where only elements changed, only the
    /// components it touched and those standing on what it touched are worked out again; a family or a setting changed, every
    /// one is.
    pub fn nested_changes_since(&self, before: Option<&Model>) -> Option<NestedChanges> {
        let any_shared = self.families.values().any(|f| f.nested.iter().any(|n| n.family.shared));
        let any_nested = || self.elements.values().any(|e| matches!(e, Element::Nested(_)));
        if !any_shared && !any_nested() {
            return None;
        }
        let only: Option<BTreeSet<Guid>> = before.filter(|b| b.same_settings(self)).and_then(|b| match self.changed_since(b) {
            crate::ids::Changed::Ids(ids) => Some(self.touched_hosts(b, &ids)),
            crate::ids::Changed::All => None,
        });
        if only.as_ref().is_some_and(BTreeSet::is_empty) {
            return None;
        }
        let in_scope = |host: &Guid| only.as_ref().is_none_or(|o| o.contains(host));
        let mut want: BTreeMap<Guid, NestedElement> = BTreeMap::new();
        // Each host's paths that can't be worked out now: the elements under them are kept as they are.
        let mut frozen: BTreeMap<Guid, Vec<Vec<Guid>>> = BTreeMap::new();
        if any_shared {
            let hosts: Vec<(Guid, &Component)> = match &only {
                Some(o) => o
                    .iter()
                    .filter_map(|g| match self.elements.get(*g) {
                        Some(Element::Component(c)) => Some((*g, c)),
                        _ => None,
                    })
                    .collect(),
                None => self
                    .elements
                    .with_guids()
                    .filter_map(|(_, g, e)| match e {
                        Element::Component(c) => Some((g, c)),
                        _ => None,
                    })
                    .collect(),
            };
            for (guid, c) in hosts {
                let (made, failed) = self.nested_of(guid, c);
                want.extend(made.into_iter().map(|n| (guid_of(guid, &n.path), n)));
                if !failed.is_empty() {
                    frozen.insert(guid, failed);
                }
            }
        }
        let mut c = NestedChanges::default();
        for (_, guid, e) in self.elements.with_guids() {
            let Element::Nested(n) = e else { continue };
            let host = match self.elements.get(n.host) {
                Some(Element::Component(c)) => Some(c),
                _ => None,
            };
            // Kept as it is: its host untouched, or it is under what can't be worked out now. Under the whole of a host that
            // can't be (its own values fail), only those whose instance its family still places.
            let under = |failed: &Vec<Guid>| {
                n.path.starts_with(failed)
                    && (!failed.is_empty()
                        || host
                            .and_then(|c| self.families.get(&c.family))
                            .is_some_and(|f| n.path.first().is_some_and(|g| f.nested_instances.iter().any(|i| i.guid == *g))))
            };
            if host.is_some() && !in_scope(&n.host) {
                continue;
            }
            // What worked out is brought up to date, under a failing path or not (a shared instance that stands though what
            // it nests can't be placed); what didn't is kept where it is under one, and goes where it isn't.
            match want.remove(&guid) {
                Some(w) if w == *n => {}
                Some(w) => c.changed.push((guid, w)),
                None if host.is_some() && frozen.get(&n.host).is_some_and(|f| f.iter().any(under)) => {}
                None => c.stale.push(guid),
            }
        }
        c.made = want.into_iter().collect();
        if !c.stale.is_empty() {
            let gone: BTreeSet<Guid> = c.stale.iter().copied().collect();
            c.tags = self
                .elements
                .with_guids()
                .filter(|(_, _, e)| matches!(e, Element::Tag(t) if gone.contains(&t.host)))
                .map(|(_, g, _)| g)
                .collect();
        }
        (!(c.stale.is_empty() && c.changed.is_empty() && c.made.is_empty())).then_some(c)
    }

    /// The components whose shared nested instances elements `ids` (changed from `before`) may have moved or changed: those
    /// among them, and those that point at one of them (their level, the plane or face they stand on).
    fn touched_hosts(&self, before: &Model, ids: &BTreeSet<Id>) -> BTreeSet<Guid> {
        let guids: BTreeSet<Guid> = ids.iter().filter_map(|id| self.elements.guid(*id).or_else(|| before.elements.guid(*id))).collect();
        let mut out = BTreeSet::new();
        let lookup = self.lookup();
        for g in &guids {
            if matches!(self.elements.get(*g), Some(Element::Component(_)))
                || matches!(before.elements.get(*g), Some(Element::Component(_)))
            {
                out.insert(*g);
            }
            for r in lookup.referrers(g) {
                if matches!(self.elements.get(r), Some(Element::Component(_)))
                    && let Some(rg) = self.elements.guid(r)
                {
                    out.insert(rg);
                }
            }
        }
        out
    }

    /// `c` done: what [`Model::nested_changes`] found.
    pub fn apply_nested(&mut self, c: NestedChanges) {
        for g in c.stale.iter().chain(&c.tags) {
            self.elements.remove(*g);
            self.pinned.remove(g);
        }
        for (g, n) in c.changed {
            if let Some(e) = self.elements.get_mut(g) {
                *e = Element::Nested(n);
            }
        }
        for (g, n) in c.made {
            let id = self.fresh_id();
            // A GUID made from others' can't be one of theirs but by a collision of 128 bits; were it, it is left out.
            let _ = self.elements.insert_as(id, g, Element::Nested(n));
        }
    }

    /// The elements of component `host`'s shared nested instances, by id, with the paths that name them.
    pub fn nested_in(&self, host: Guid) -> Vec<(Id, &[Guid])> {
        self.lookup()
            .referrers(&host)
            .filter_map(|id| match self.elements.get(id) {
                Some(Element::Nested(n)) if n.host == host => Some((id, n.path.as_slice())),
                _ => None,
            })
            .collect()
    }

    /// Each of component `host`'s shared nested instances as a view through `project` (a model point to its pixel there, none
    /// where it can't be seen) sees it: the outline round each of its own solids' corners. What a section, an elevation and
    /// the 3D view pick it by after its host, and outline it with, as a plan does by `render::NestedPick`.
    pub fn nested_seen(&self, host: Id, project: &dyn Fn(P3) -> Option<(f32, f32)>) -> Vec<crate::render::NestedPick> {
        self.nested_seen_with(host, project, |c| self.component_pieces(c))
    }

    pub(crate) fn nested_seen_with(
        &self,
        host: Id,
        project: &dyn Fn(P3) -> Option<(f32, f32)>,
        pieces: impl FnOnce(&crate::model::Component) -> Vec<Piece>,
    ) -> Vec<crate::render::NestedPick> {
        let Some(guid) = self.elements.guid(host) else { return Vec::new() };
        let Some(Element::Component(c)) = self.elements.get(host) else { return Vec::new() };
        if !self.families.get(&c.family).is_some_and(|f| f.nested.iter().any(|n| n.family.shared)) {
            return Vec::new();
        }
        let shared = self.nested_in(guid);
        if shared.is_empty() {
            return Vec::new();
        }
        let pieces = pieces(c);
        shared
            .into_iter()
            .filter_map(|(id, path)| {
                let rings: Vec<Vec<(f32, f32)>> = pieces
                    .iter()
                    .filter(|p| p.nested == path)
                    .filter_map(|p| {
                        let seen: Option<Vec<crate::geom::P2>> = p
                            .tris
                            .iter()
                            .flatten()
                            .map(|q| project(*q).map(|(x, y)| crate::geom::P2(f64::from(x), f64::from(y))))
                            .collect();
                        let hull = crate::geom::hull(seen?);
                        (hull.len() > 2).then(|| hull.iter().map(|q| (q.0 as f32, q.1 as f32)).collect())
                    })
                    .collect();
                (!rings.is_empty()).then_some(crate::render::NestedPick { id, host, depth: path.len(), rings, lines: Vec::new() })
            })
            .collect()
    }

    /// Nested element `n`'s solids in the model: those of its host's that are its own, placed where the host stands. A
    /// shared instance nested inside it is an element of its own, so its pieces aren't among these.
    pub fn nested_pieces(&self, n: &NestedElement) -> Vec<Piece> {
        let Some(Element::Component(c)) = self.elements.get(n.host) else { return Vec::new() };
        self.component_pieces(c).into_iter().filter(|p| p.nested == n.path).collect()
    }

    /// The element of the shared nested instance nested element `n` is nested in, where it is nested in one (three levels
    /// down and deeper): the one its host and its path less its last make. None for one its host's family places itself.
    pub fn nested_parent(&self, n: &NestedElement) -> Option<Id> {
        let (_, up) = n.path.split_last()?;
        if up.is_empty() {
            return None;
        }
        let id = self.elements.id(guid_of(n.host, up))?;
        matches!(self.elements.get(id), Some(Element::Nested(_))).then_some(id)
    }

    /// Nested element `n`'s family as its host's family nests it (not a family of the project's of the same name), and its
    /// values there: its type's, with what each host on the way binds.
    pub fn nested_definition(&self, n: &NestedElement) -> Option<(&crate::family::Family, BTreeMap<String, crate::family::Val>)> {
        let c = self.nested_host(n)?;
        let f = self.families.get(&c.family)?;
        let values = f.values(&c.type_name, &c.params).ok()?;
        f.nested_values(&n.path, &values)
    }

    /// The family element `e` is of, as it is defined for it: a component's, a door's or a window's in the project, and a
    /// shared nested instance's as its host's family nests it.
    pub fn family_of(&self, e: &Element) -> Option<&crate::family::Family> {
        match e {
            Element::Nested(n) => self.nested_definition(n).map(|(f, _)| f),
            _ => e.family().and_then(|(f, _)| self.families.get(f)),
        }
    }

    /// Nested element `n`'s host component, where it is one.
    pub fn nested_host(&self, n: &NestedElement) -> Option<&Component> {
        match self.elements.get(n.host) {
            Some(Element::Component(c)) => Some(c),
            _ => None,
        }
    }
}
