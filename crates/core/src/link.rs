//! Linked models, as Revit's Link Revit: another project's walls, floors, roofs, columns, stairs and the rest of what it
//! builds, drawn in this one's views and taken for a reference. Nothing of it is the project's: the file holds a [`Link`]
//! (a name, a path, where it stands and how far it is turned), a command can't select or edit what it shows, and the
//! schedules, the IFC and the checks never see it.
//!
//! The views draw [`seen`], this project with its links brought in under ids from [`LINKED`] up, so plans, sections, the 3D
//! view and snapping all find a link's elements the way they find the project's own. Each link's level at an elevation this
//! project has a level at stands on that level; the others come in as levels of their own, named after the link.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub mod manage;
pub mod shown;

use crate::commands::{Motion, transformed};
use crate::geom::P2;
use crate::ids::{Guid, Id, LINKED};
use crate::model::{Element, Model};

/// How close two levels' elevations must be, mm, for a link's level to stand on this project's.
const SAME_LEVEL: f64 = 1.0;

/// Whether `id` is an element of a link: the views' [`seen`] model has them, the project never does.
pub fn is_linked(id: Id) -> bool {
    id >= LINKED
}

/// The owner of the fills that union what the links shown as underlays build in a plan: no element has it, a pick never answers
/// it, and the drawing puts it under the project's with the rest of them.
pub(crate) const UNION: Id = Id::MAX;

/// What of a linked project is drawn: what is built. Its views, sheets, schedules and annotation stay in it, and so do its
/// own links, its parts, which are of what it builds, and its project's information (an IFC's IfcProject, which has no place in
/// plan: brought, it failed the link).
fn built(e: &Element) -> bool {
    !matches!(
        e,
        Element::Grid(_)
            | Element::ScopeBox(_)
            | Element::Room(_)
            | Element::Dimension(_)
            | Element::Tag(_)
            | Element::Section(_)
            | Element::Elevation(_)
            | Element::Sheet(_)
            | Element::Viewport(_)
            | Element::Text(_)
            | Element::DetailLine(_)
            | Element::FilledRegion(_)
            | Element::DetailGroup(_)
            | Element::RepeatingDetail(_)
            | Element::Spot(_)
            | Element::NorthArrow(_)
            | Element::Schedule(_)
            | Element::View3D(_)
            | Element::PlanView(_)
            | Element::DetailView(_)
            | Element::DraftingView(_)
            | Element::PanelSchedule(_)
            | Element::RebarDetail(_)
            | Element::ColumnSchedule(_)
            | Element::ProjectInfo(_)
            | Element::Part(_)
            | Element::Link(_)
            | Element::Circuit(_)
    )
}

/// The most link types a project holds.
pub const MAX_TYPES: usize = 10_000;

/// A file the project links, as Revit's link types: what its instances, the [`crate::model::Link`]s, share. It is made with the
/// first link of its file and goes with the last.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkType {
    /// The `.bimc` (or earlier `.bimcraft`) or `.ifc` it reads, as it was given: a relative one is relative to this project's file.
    pub path: String,
    /// Unloaded, as Manage Links unloads it: its links stay where they stand and draw nothing, and opening the project doesn't
    /// read its file. `reload` loads it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unloaded: bool,
}

/// What a link type of the file at `path` is called: the file's name, numbered where `types` has another of it.
pub fn type_name(types: &BTreeMap<String, LinkType>, path: &str) -> String {
    let stem = std::path::Path::new(path).file_stem().map_or_else(|| "Link".to_string(), |s| s.to_string_lossy().into_owned());
    let stem: String = if stem.trim().is_empty() { "Link".into() } else { stem.chars().take(crate::model::MAX_TEXT - 12).collect() };
    free(&stem, |n| types.contains_key(n))
}

/// `name`, numbered from 2 where `taken` says it is.
pub fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|n| format!("{name} {n}")).find(|n| !taken(n)).unwrap_or_default()
}

impl Model {
    /// The file link `l` reads, as the project keeps its path: empty where its type is gone, which [`Model::check`] refuses.
    pub fn link_path(&self, l: &crate::model::Link) -> &str {
        self.link_types.get(&l.type_name).map_or("", |t| t.path.as_str())
    }

    /// Whether link `l`'s file is unloaded.
    pub fn link_unloaded(&self, l: &crate::model::Link) -> bool {
        self.link_types.get(&l.type_name).is_some_and(|t| t.unloaded)
    }

    /// What link `l` reads, where it is loaded.
    pub fn link_source(&self, l: &crate::model::Link) -> Option<&Arc<Model>> {
        self.loaded.get(self.link_path(l))
    }

    /// The link type that reads `path`, by name.
    pub fn link_type_of(&self, path: &str) -> Option<&str> {
        self.link_types.iter().find(|(_, t)| t.path == path).map(|(n, _)| n.as_str())
    }

    /// The link types no link is of.
    pub fn unplaced_link_types(&self) -> Vec<String> {
        if self.link_types.is_empty() {
            return Vec::new();
        }
        let lookup = self.lookup();
        let placed: BTreeSet<&str> = lookup
            .rare("link")
            .filter_map(|id| if let Some(Element::Link(l)) = self.elements.get(id) { Some(l.type_name.as_str()) } else { None })
            .collect();
        self.link_types.keys().filter(|n| !placed.contains(n.as_str())).cloned().collect()
    }

    /// Link types `gone` taken out, with what they loaded and what the views say of them.
    pub fn forget_link_types(&mut self, gone: &[String]) {
        for n in gone {
            if let Some(t) = self.link_types.remove(n)
                && !self.link_types.values().any(|o| o.path == t.path)
            {
                self.loaded.remove(&t.path);
            }
        }
        let views = self.elements.values_mut().filter_map(crate::graphics::graphics_mut);
        for g in views.chain(self.view_templates.values_mut().map(|t| &mut t.graphics)).filter(|g| !g.links.is_empty()) {
            g.links.forget(gone, &BTreeSet::new());
        }
    }

    /// 97 to 98: a link held its file's path itself. Each path is a link type now, which every link of it is of.
    pub(crate) fn typed_links(&mut self) {
        let old: Vec<(Id, String, bool)> = self
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Link(l) if l.type_name.is_empty() => Some((*id, l.old_path.clone(), l.old_unloaded)),
                _ => None,
            })
            .collect();
        for (id, path, unloaded) in old {
            let name = match self.link_type_of(&path) {
                Some(n) => n.to_string(),
                None => {
                    let n = type_name(&self.link_types, &path);
                    self.link_types.insert(n.clone(), LinkType { path, unloaded: false });
                    n
                }
            };
            if let Some(t) = self.link_types.get_mut(&name) {
                t.unloaded |= unloaded;
            }
            if let Some(Element::Link(l)) = self.elements.get_mut(id) {
                l.type_name = name;
                l.old_path.clear();
                l.old_unloaded = false;
            }
        }
    }
}

/// How a link is placed, as Revit's positioning: by hand, its Project Base Point on this project's, or by shared
/// coordinates, its active location's (or a named one's) map coordinates where this project's active location puts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum By {
    #[default]
    Manual,
    Base,
    Shared,
}

impl By {
    pub const NAMES: &str =
        "manual (at `at`, turned `angle`), base (its Project Base Point on this project's) or shared (by shared coordinates)";

    pub fn parse(s: &str) -> Option<By> {
        Some(match s {
            "manual" | "origin" => By::Manual,
            "base" => By::Base,
            "shared" => By::Shared,
            _ => return None,
        })
    }

    pub fn is_default(&self) -> bool {
        *self == By::Manual
    }
}

/// Where link `l` of project `to`, reading `from`, stands: its origin in plan, its turn about it (degrees, counter-clockwise)
/// and how far it is raised. By hand, as it says; base point on base point, turned `angle` about it; by shared coordinates,
/// the link's location carried to this project's active one (a link has no scale: the two locations' scales are taken as one).
pub fn placement(to: &Model, l: &crate::model::Link, from: &Model) -> (P2, f64, f64) {
    match l.by {
        By::Manual => (l.at, l.angle, l.raised),
        By::Base => {
            let (hb, lb) = (to.coordinates.base, from.coordinates.base);
            let (sin, cos) = l.angle.to_radians().sin_cos();
            let turned = P2(lb[0] * cos - lb[1] * sin, lb[0] * sin + lb[1] * cos);
            (P2(hb[0] - turned.0, hb[1] - turned.1), l.angle, hb[2] - lb[2])
        }
        By::Shared => {
            let theirs = l.location.as_deref().and_then(|n| from.site_named(n)).unwrap_or(from.site());
            let here = to.site().to_internal(theirs.to_shared([0.0; 3]));
            (P2(here[0], here[1]), theirs.rotation - to.site().rotation, here[2])
        }
    }
}

/// The model the views draw: `m`, with what each of its loaded links builds. The model itself where it links nothing.
/// A link that can't be brought in is left out.
pub fn seen(m: &Arc<Model>) -> Arc<Model> {
    made(m).0
}

/// Where each element the views' model brought in comes from: by its id there, the link (this project's element) and its GUID
/// in the linked file.
pub type Origins = BTreeMap<Id, (Id, Guid)>;

/// [`seen`] of `m`, and where what it brought in comes from.
pub(crate) fn made(m: &Arc<Model>) -> (Arc<Model>, Arc<Origins>) {
    if m.loaded.is_empty() {
        return (Arc::clone(m), Arc::default());
    }
    // The links from the lookup, in order of id, rather than from every element: a plan and a dimension ask this.
    let lookup = m.lookup();
    let links: Vec<(Id, &crate::model::Link, &Arc<Model>)> = lookup
        .rare("link")
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Link(l)) => m.link_source(l).map(|other| (id, l, other)),
            _ => None,
        })
        .collect();
    if links.is_empty() {
        return (Arc::clone(m), Arc::default());
    }
    let mut out = (**m).clone();
    let mut origins = Origins::new();
    for (id, l, other) in links {
        // ponytail: a link that fails (a file whose parts clash with this project's) is drawn as not there; the status of
        // `reload` says which links are loaded.
        if let Ok(ids) = bring(&mut out, l, other) {
            origins.extend(ids.into_iter().filter_map(|(from, here)| Some((here, (id, other.elements.guid(from)?)))));
        }
    }
    let origins = Arc::new(origins);
    // The views' model says itself which link each element is of: what a view's look of one link's elements goes by.
    out.origins = Arc::clone(&origins);
    (Arc::new(out), origins)
}

/// What the views draw of a project, kept from one of its models to the next: a model with links brings in every element
/// they build (a tower's IFC links, 170,000 of them, took seconds), so after an edit the one before is brought up to date by
/// what the edit changed, as long as nothing a link stands on changed (a link, a level, the project's information or
/// settings, the loaded files). Then what is derived from the views' model (its lookup, its walls' index, a plan, the 3D scene)
/// follows the edit too, rather than starting again. Shared by the threads that ask.
#[derive(Default)]
pub struct Views {
    /// The project's model, what the views draw of it, and where what that brought in comes from.
    last: std::sync::Mutex<Option<Kept>>,
}

type Kept = (Arc<Model>, Arc<Model>, Arc<Origins>);

impl Clone for Views {
    fn clone(&self) -> Views {
        Views { last: std::sync::Mutex::new(self.last.lock().ok().and_then(|l| l.clone())) }
    }
}

impl Views {
    /// [`seen`] of `m`: the one kept, when it is of `m`; else the one kept brought up to date, where it can be; else made.
    pub fn of(&self, m: &Arc<Model>) -> Arc<Model> {
        self.kept(m).1
    }

    /// Element `id` of the views' model of `m` as its link holds it: the link (this project's element) and the element's GUID
    /// in the linked file ([`origin_of`]).
    pub fn origin_of(&self, m: &Arc<Model>, id: Id) -> Option<(Id, Guid)> {
        if !is_linked(id) {
            return None;
        }
        self.kept(m).2.get(&id).copied()
    }

    fn kept(&self, m: &Arc<Model>) -> Kept {
        let kept = self.last.lock().ok().and_then(|l| l.clone());
        if let Some(k) = &kept
            && Arc::ptr_eq(&k.0, m)
        {
            return k.clone();
        }
        let next = match kept.and_then(|(host, was, origins)| Some((patched(&host, &was, m)?, origins))) {
            Some(next) => {
                // Its twin, which tests hold it to: the views' model made from nothing.
                #[cfg(test)]
                {
                    let whole = made(m);
                    let (differ, settings) = whole.0.diff(&next.0);
                    assert_eq!(whole.1, next.1, "where the views' elements come from, brought up to date, differs from made anew");
                    assert!(
                        differ.is_empty() && !settings,
                        "the views' model brought up to date differs from the one made anew at {differ:?}"
                    );
                }
                next
            }
            None => {
                #[cfg(test)]
                MADE.with(|n| n.set(n.get() + 1));
                made(m)
            }
        };
        let kept = (Arc::clone(m), next.0, next.1);
        if let Ok(mut last) = self.last.lock() {
            *last = Some(kept.clone());
        }
        kept
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread's [`Views`] made the views' model from nothing.
    static MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The views' model of `m`, from `was`, the one of `before`, by what changed from `before` to `m`: none where only making it
/// again can say (the links, a level, the project's information or any setting changed, a GUID of a link's element taken).
fn patched(before: &Arc<Model>, was: &Arc<Model>, m: &Arc<Model>) -> Option<Arc<Model>> {
    // Nothing was brought in: making it again is as quick.
    if Arc::ptr_eq(before, was) || m.loaded.is_empty() {
        return None;
    }
    let crate::ids::Changed::Ids(ids) = m.changed_since(before) else { return None };
    let bears = |e: &Element| matches!(e, Element::Link(_) | Element::Level(_) | Element::ProjectInfo(_));
    if ids.iter().any(|id| is_linked(*id) || before.elements.get(*id).is_some_and(bears) || m.elements.get(*id).is_some_and(bears)) {
        return None;
    }
    let mut out = (**was).clone();
    for id in ids {
        match (m.elements.get(id), m.elements.guid(id)) {
            (Some(e), Some(g)) => out.elements.insert_as(id, g, e.clone()).ok()?,
            _ => {
                out.elements.remove(id);
            }
        }
    }
    // What `same_settings` leaves to the elements' side: the rules, which the views don't draw, but kept as the project has them.
    out.building_code.clone_from(&m.building_code);
    out.stair_rules.clone_from(&m.stair_rules);
    out.building_codes.clone_from(&m.building_codes);
    out.next_id = out.next_id.max(m.next_id);
    Some(Arc::new(out))
}

/// A first-level link and the elements it actually contributed to a coordination run.
pub(crate) struct Participation {
    pub id: Id,
    pub guid: Guid,
    pub name: String,
    pub path: String,
    pub status: &'static str,
    pub reason: Option<String>,
    pub nested: usize,
}

pub(crate) struct Federation {
    pub model: Arc<Model>,
    /// Runtime id -> (index in links, GUID in the source file).
    pub origins: BTreeMap<Id, (usize, Guid)>,
    pub links: Vec<Participation>,
}

/// The view's placement and insertion path, recording outcomes and preserving source GUIDs even
/// when the view had to allocate different ones. Exclusions match a link name or its stored path.
pub(crate) fn for_coordination(m: &Arc<Model>, exclude: &[String]) -> Federation {
    let mut out = None;
    let mut origins = BTreeMap::new();
    let mut of_links = Origins::new();
    let mut links = Vec::new();
    for (id, guid, e) in m.elements.with_guids() {
        let Element::Link(link) = e else { continue };
        let mut part = Participation {
            id,
            guid,
            name: link.name.clone(),
            path: m.link_path(link).to_string(),
            status: "missing",
            reason: None,
            nested: 0,
        };
        if exclude.iter().any(|name| name == &link.name || name == m.link_path(link) || name == &guid.to_string()) {
            part.status = "excluded";
        } else if m.link_unloaded(link) {
            part.status = "unloaded";
        } else if let Some(source) = m.link_source(link) {
            part.nested = source.elements.values().filter(|e| matches!(e, Element::Link(_))).count();
            let combined = out.get_or_insert_with(|| (**m).clone());
            match bring(combined, link, source) {
                Ok(ids) => {
                    part.status = "included";
                    for (source_id, runtime_id) in ids {
                        if let Some(guid) = source.elements.guid(source_id) {
                            origins.insert(runtime_id, (links.len(), guid));
                            of_links.insert(runtime_id, (id, guid));
                        }
                    }
                }
                Err(reason) => {
                    part.status = "failed";
                    part.reason = Some(reason);
                }
            }
        }
        links.push(part);
    }
    if let Some(out) = &mut out {
        out.origins = Arc::new(of_links);
    }
    Federation { model: out.map_or_else(|| Arc::clone(m), Arc::new), origins, links }
}

/// Resolve host or linked source identities to the IDs of the model drawn in 3D.
pub fn coordination_elements(m: &Arc<Model>, sources: &[(Option<Guid>, Guid)]) -> Vec<Id> {
    if sources.iter().all(|(link, _)| link.is_none()) {
        return sources.iter().filter_map(|(_, source)| m.elements.id(*source)).collect();
    }
    let federation = for_coordination(m, &[]);
    sources
        .iter()
        .filter_map(|&(link, source)| {
            if let Some(link) = link {
                federation.origins.iter().find_map(|(&id, &(idx, guid))| {
                    (guid == source && federation.links.get(idx).is_some_and(|l| l.guid == link)).then_some(id)
                })
            } else {
                m.elements.id(source)
            }
        })
        .collect()
}

/// The link (this project's element) element `id` of the views' [`seen`] model comes from; none for one of the project's own.
pub fn link_of(m: &Arc<Model>, id: Id) -> Option<Id> {
    origin_of(m, id).map(|(link, _)| link)
}

/// What link `l` builds, in `to`: turned and moved as the link says, on `to`'s levels where they stand at the same height.
/// Each element brought in: its id in the link's model, and its id in `to`.
fn bring(to: &mut Model, l: &crate::model::Link, from: &Model) -> Result<BTreeMap<Id, Id>, String> {
    let mut other = from.clone();
    other.elements.retain(|_, e| matches!(e, Element::Level(_)) || built(e));
    let all: BTreeSet<Id> = other.elements.keys().copied().collect();
    // Turned about its origin, then moved to where it stands, and raised.
    let (at, angle, dz) = placement(to, l, from);
    let (sin, cos) = angle.to_radians().sin_cos();
    let map = |p: P2| P2(p.0 * cos - p.1 * sin + at.0, p.0 * sin + p.1 * cos + at.1);
    let motion = Motion { map: &map, slide: None, mirror: false };
    for id in &all {
        if matches!(other.elements.get(*id), Some(Element::Level(_))) {
            continue;
        }
        let e = transformed("link", &other, *id, &motion, &all)?;
        other.elements.insert(*id, e);
    }
    // Its shared nested instances' elements stand where their hosts now do (T6b).
    other.sync_nested();
    // A level that stands where one of this project's does is that one; another is the link's own.
    let mut matched = BTreeSet::new();
    for id in &all {
        let Some(Element::Level(lv)) = other.elements.get_mut(*id) else { continue };
        lv.elevation += dz;
        let here = to.levels().into_iter().find(|(_, t)| (t.elevation - lv.elevation).abs() < SAME_LEVEL);
        match here {
            Some((_, t)) => {
                lv.name = t.name.clone();
                matched.insert(*id);
            }
            None => lv.name = format!("{}: {}", l.name, lv.name),
        }
    }
    let ask: Vec<Id> = all.difference(&matched).copied().collect();
    if ask.is_empty() {
        return Ok(BTreeMap::new());
    }
    // Library and parameter imports can fail after staging some entries. Keep a failed link out of
    // both the drawn federation and the checked one, including any partially imported resources.
    let mut staged = to.clone();
    let inserted = crate::insert::insert_as(&mut staged, &other, &ask, true, &BTreeSet::new(), None)?;
    *to = staged;
    Ok(inserted.ids)
}

/// Element `id` of the views' [`seen`] model as its link holds it: the link (this project's element) and the element's GUID
/// in the linked file, which never changes and which a dimension measuring to it keeps (`Reference::link`). None for one of
/// the project's own. A file linked twice brings its elements in twice, the second time as copies with GUIDs of their own,
/// so the views' GUID alone can't say which. Makes the views' model: [`Views::origin_of`] keeps it.
pub fn origin_of(m: &Arc<Model>, id: Id) -> Option<(Id, Guid)> {
    if !is_linked(id) {
        return None;
    }
    made(m).1.get(&id).copied()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::engine::Session;
    use std::path::{Path, PathBuf};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    /// A box of walls with a door, saved to a file: the path.
    fn architect(name: &str) -> String {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        run(&mut s, "door", json!({"at": [2000, 0]}));
        let path = std::env::temp_dir().join(format!("bimcraft-link-{name}-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        path
    }

    fn walls(m: &Model) -> Vec<(Id, crate::model::Wall)> {
        m.elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Wall(w) => Some((*id, w.clone())),
                _ => None,
            })
            .collect()
    }

    /// What the views draw is kept from one model to the next: an edit, an undo and a redo bring it up to date (each held to the
    /// one made from nothing, by [`Views::of`]'s twin), and only what a link stands on (a level, a link) makes it again.
    #[test]
    fn the_views_model_follows_an_edit_rather_than_bringing_every_link_in_again() {
        let path = architect("views");
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path, "at": [20000, 0]}));
        let made = || MADE.with(std::cell::Cell::get);
        let before = made();
        let first = s.seen();
        assert_eq!(made(), before + 1, "the first is made");
        let linked: Vec<Id> = first.elements.keys().copied().filter(|id| is_linked(*id)).collect();
        assert!(!linked.is_empty());
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}))["ids"][0].as_u64().unwrap() as Id;
        let after = s.seen();
        assert!(after.elements.contains_key(wall), "the new wall is drawn");
        run(&mut s, "move", json!({"ids": [wall], "by": [0, 1000]}));
        run(&mut s, "door", json!({"at": [2500, 1000]}));
        let _ = s.seen();
        run(&mut s, "undo", json!({}));
        let _ = s.seen();
        run(&mut s, "redo", json!({}));
        let _ = s.seen();
        run(&mut s, "delete", json!({"ids": [wall]}));
        let now = s.seen();
        assert!(!now.elements.contains_key(wall), "the wall deleted is gone from the views");
        assert_eq!(made(), before + 1, "no edit of the project's own made the views' model again");
        let origin = s.views.origin_of(&s.model, linked[0]);
        assert_eq!(origin, origin_of(&s.model, linked[0]), "where a linked element comes from, kept or found again");
        assert!(origin.is_some());
        // A level is what a link's levels stand on: the views' model is made again.
        run(&mut s, "level", json!({"name": "Level 9", "elevation": 9000}));
        let _ = s.seen();
        assert_eq!(made(), before + 2);
        let _ = std::fs::remove_file(&path);
    }

    /// With a link of a hundred thousand elements in halftone, the look of every view held an override for each, made again at
    /// each draw and for each snap of the pointer. Its link is said once, and the look is kept with the model and an
    /// edit brings it up to date.
    #[test]
    fn a_views_look_is_kept_and_follows_an_edit_with_a_link() {
        let path = architect("look");
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path, "at": [20000, 0]}));
        let level = s.model.levels()[0].0;
        let key = s.model.guid(level);
        let name = s.model.link_types.keys().next().unwrap().clone();
        run(&mut s, "graphics", json!({"view": level, "links": {name: {"halftone": true}}}));
        let own = crate::graphics::graphics_of(&s.model, key).cloned().unwrap_or_default();
        let made = || crate::derived::LOOKS_MADE.with(std::cell::Cell::get);
        let seen = s.seen();
        let before = made();
        let look = crate::graphics::Look::with(&seen, &own);
        assert_eq!(made(), before + 1, "the first is made");
        let linked = seen
            .elements
            .keys()
            .copied()
            .find(|id| is_linked(*id) && seen.elements.get(*id).is_some_and(|e| matches!(e, Element::Wall(_))))
            .unwrap();
        assert!(look.halftone(linked), "a link's wall in halftone, as the view says");
        let _ = crate::graphics::Look::with(&seen, &own);
        assert_eq!(made(), before + 1, "asked again, it is kept");
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}))["ids"][0].as_u64().unwrap() as Id;
        let seen = s.seen();
        let look = crate::graphics::Look::with(&seen, &own);
        assert!(!look.halftone(wall), "the project's own wall is drawn as it is");
        assert!(look.halftone(linked));
        run(&mut s, "move", json!({"ids": [wall], "by": [0, 1000]}));
        let _ = crate::graphics::Look::with(&s.seen(), &own);
        assert_eq!(made(), before + 1, "an edit brought it up to date");
        let _ = std::fs::remove_file(&path);
    }

    /// The window reads a big file on a thread of its own, with its box, and hands it over: `link` and `insert` take it, once, rather
    /// than read the file again.
    #[test]
    fn a_project_read_on_another_thread_is_what_link_and_insert_take() {
        let path = architect("ready");
        let read = crate::commands::read_project(Path::new(&path), Some(Arc::new(crate::progress::Progress::new()))).unwrap();
        let _ = std::fs::remove_file(&path);
        let mut s = Session::new();
        s.ready = Some((PathBuf::from(&path), Arc::clone(&read)));
        run(&mut s, "link", json!({"path": path}));
        assert!(s.ready.is_none(), "taken");
        assert_eq!(walls(&seen(&s.model)).len(), 4);
        // Taken once: the file is gone, so the next read of it fails.
        assert!(s.execute("link", &json!({"path": path})).is_err());
        let mut s = Session::new();
        s.ready = Some((PathBuf::from(&path), read));
        run(&mut s, "insert", json!({"path": path}));
        assert_eq!(walls(&s.model).len(), 4);
        // Another file's is left for its own command.
        s.ready = Some((PathBuf::from("/elsewhere.bimc"), Arc::new(Model::new("Elsewhere"))));
        assert!(s.execute("insert", &json!({"path": path})).is_err());
        assert!(s.ready.is_some());
    }

    /// An IFC brings its project's information (IfcProject), and a project of ours may hold a panel schedule, a rebar detail
    /// or a callout: none is built, none has a place in plan, and the link was drawn as not there at all for them.
    #[test]
    fn an_ifc_link_and_a_project_with_its_information_and_views_are_drawn() {
        let mut a = Session::new();
        run(&mut a, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        run(&mut a, "project_info", json!({"name": "Tower", "number": "PN236414", "client": "Owner"}));
        let dir = std::env::temp_dir();
        let ifc = dir.join(format!("bimcraft-link-ifc-{}.ifc", std::process::id())).to_string_lossy().into_owned();
        std::fs::write(&ifc, crate::ifc::export(&a.model)).unwrap();
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": ifc, "name": "Architecture"}));
        let _ = std::fs::remove_file(&ifc);
        let other = s.model.loaded.values().next().unwrap();
        assert!(other.elements.values().any(|e| matches!(e, Element::ProjectInfo(_))), "the IFC brought its project's information");
        assert_eq!(walls(&seen(&s.model)).len(), 4, "the IFC link is drawn");

        run(&mut a, "detail_view", json!({"parent": "Level 1", "region": [[-500, -500], [3000, 3000]]}));
        assert!(a.model.elements.values().any(|e| matches!(e, Element::DetailView(_))), "a callout");
        let path = dir.join(format!("bimcraft-link-info-{}.bimcraft", std::process::id())).to_string_lossy().into_owned();
        run(&mut a, "save", json!({"path": path}));
        let mut s = Session::new();
        // Turned, as a callout never is.
        run(&mut s, "link", json!({"path": path, "name": "Architecture", "angle": 30}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(walls(&seen(&s.model)).len(), 4, "the project's link is drawn");
    }

    #[test]
    fn a_link_is_drawn_in_the_views_and_is_not_the_projects() {
        let path = architect("seen");
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path, "name": "Architecture", "at": [1000, 2000]}));
        let _ = std::fs::remove_file(&path);
        assert!(walls(&s.model).is_empty(), "the project has no wall of its own");
        let seen = seen(&s.model);
        let linked = walls(&seen);
        assert_eq!(linked.len(), 4);
        assert!(linked.iter().all(|(id, _)| is_linked(*id)), "{linked:?}");
        // Moved by the link's place, on the level of this project at the same height.
        let (_, w) = linked.iter().min_by(|a, b| a.1.start.0.total_cmp(&b.1.start.0)).unwrap();
        assert_eq!(w.start, P2(1000.0, 2000.0));
        let level = s.model.levels()[0].0;
        assert!(linked.iter().all(|(_, w)| seen.same(w.level, level)));
        assert_eq!(seen.levels().len(), 2, "no level came in");
        // What the project would count, check or write doesn't have it.
        assert_eq!(s.model.check(), Ok(()));
        assert!(!crate::ifc::export(&s.model).contains("IFCWALL"));
    }

    #[test]
    fn a_linked_element_names_its_link() {
        let path = architect("owner");
        let mut s = Session::new();
        let a = run(&mut s, "link", json!({"path": path, "name": "A"}))["id"].as_u64().unwrap();
        let b = run(&mut s, "link", json!({"path": path, "name": "B", "at": [20_000, 0]}))["id"].as_u64().unwrap();
        let _ = std::fs::remove_file(&path);
        let seen = seen(&s.model);
        for (id, w) in walls(&seen) {
            let want = if w.start.0 >= 19_000.0 { b } else { a };
            assert_eq!(link_of(&s.model, id), Some(want));
        }
        assert_eq!(link_of(&s.model, a), None, "the link itself is the project's own");
    }

    #[test]
    fn a_link_turns_about_its_origin() {
        let path = architect("turned");
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path, "angle": 90}));
        let _ = std::fs::remove_file(&path);
        let seen = seen(&s.model);
        let ends: Vec<(i64, i64)> = walls(&seen).iter().map(|(_, w)| (w.end.0.round() as i64, w.end.1.round() as i64)).collect();
        // The corner (8000, 0) of the box is at (0, 8000) after a quarter turn.
        assert!(ends.contains(&(0, 8000)), "{ends:?}");
    }

    #[test]
    fn a_level_at_another_height_comes_in_named_after_the_link() {
        let mut s = Session::new();
        let mut other = Session::new();
        run(&mut other, "level", json!({"name": "Roof deck", "elevation": 9100}));
        run(&mut other, "wall", json!({"points": [[0, 0], [4000, 0]], "level": "Roof deck"}));
        let path = std::env::temp_dir().join(format!("bimcraft-link-levels-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut other, "save", json!({"path": path}));
        run(&mut s, "link", json!({"path": path, "name": "Shell"}));
        let _ = std::fs::remove_file(&path);
        let seen = seen(&s.model);
        let names: Vec<String> = seen.levels().iter().map(|(_, l)| l.name.clone()).collect();
        assert!(names.contains(&"Shell: Roof deck".to_string()), "{names:?}");
        assert_eq!(s.model.levels().len(), 2);
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bimcraft-link-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn plans_draw_a_link_as_the_projects_own_and_never_pick_it() {
        use crate::render::{self, Prim, View};
        let path = architect("plan");
        let mut direct = Session::new();
        run(&mut direct, "open", json!({"path": path}));
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        let view = View { angle: 0.0, scale: 0.08, cx: 4000.0, cy: 3000.0, width: 800, height: 600 };
        let level = s.model.levels()[0].0;
        let own = render::draw(&direct.model, level, view);
        let linked = render::draw(&seen(&s.model), level, view);
        let darkest = |d: &render::Drawing| {
            d.paint_prims()
                .map(|(_, p)| p)
                .map(|p| match p {
                    Prim::Fill { color, .. } | Prim::Line { color, .. } => color.0.min(color.1).min(color.2),
                    Prim::Image { .. } | Prim::Text { .. } => 255,
                })
                .min()
        };
        assert!(darkest(&own) < Some(60), "a plan's lines are dark");
        assert_eq!(darkest(&linked), darkest(&own), "a link is as dark as the project's own");
        // The wall stands at (6000, 0): picked in the project's plan, not through the link.
        let at = view.px(P2(6000.0, 0.0));
        assert!(own.pick(at, 4.0).is_some());
        assert_eq!(linked.pick(at, 4.0), None);
        assert!(linked.in_box((0.0, 0.0), (800.0, 600.0), true).is_empty());
    }

    #[test]
    fn the_3d_view_draws_a_link_and_never_picks_it() {
        use crate::graphics::Look;
        use crate::view3d::Scene;
        let path = architect("3d");
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        let m = seen(&s.model);
        let scene = Scene::new(&m);
        let cam = scene.fit(30.0, 30.0, 400, 300);
        let image = scene.render_in(&cam, &[], &Look::of_3d(&m));
        let mut drawn = 0;
        for x in (0..400).step_by(5) {
            for y in (0..300).step_by(5) {
                drawn += usize::from(image.color(f64::from(x), f64::from(y)) != crate::render::PAPER);
                assert!(image.pick(f64::from(x), f64::from(y)).is_none_or(|id| !is_linked(id)));
            }
        }
        assert!(drawn > 100, "the walls show: {drawn} pixels");
        assert!(image.shows().iter().all(|id| !is_linked(*id)));
        assert!(image.in_box((0.0, 0.0), (400.0, 300.0), true).iter().all(|id| !is_linked(*id)));
    }

    #[test]
    fn a_link_to_an_ifc_file_is_drawn_too() {
        let mut other = Session::new();
        run(&mut other, "wall", json!({"points": [[0, 0], [5000, 0], [5000, 4000]]}));
        let path = std::env::temp_dir().join(format!("bimcraft-link-ifc-{}.ifc", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut other, "save", json!({"path": path}));
        let mut s = Session::new();
        let made = run(&mut s, "link", json!({"path": path, "at": [100, 200]}));
        let _ = std::fs::remove_file(&path);
        assert!(made["elements"].as_u64().unwrap() > 0, "{made}");
        assert!(!walls(&seen(&s.model)).is_empty());
    }

    /// A project's links are read side by side when it opens, each file once however many instances read it; one that can't be
    /// read is listed by each instance's name and the others load.
    #[test]
    fn a_projects_links_are_read_side_by_side_when_it_opens() {
        let d = dir("side");
        let (a, b, project) = (d.join("a.bimcraft"), d.join("b.bimcraft"), d.join("project.bimcraft"));
        let mut other = Session::new();
        run(&mut other, "wall", json!({"points": [[0, 0], [8000, 0]]}));
        run(&mut other, "save", json!({"path": a}));
        run(&mut other, "wall", json!({"points": [[0, 2000], [8000, 2000]]}));
        run(&mut other, "save", json!({"path": b}));
        let mut s = Session::new();
        run(&mut s, "save", json!({"path": project}));
        run(&mut s, "link", json!({"path": "a.bimcraft", "name": "A"}));
        run(&mut s, "link", json!({"path": "a.bimcraft", "name": "A again", "at": [0, 10000]}));
        run(&mut s, "link", json!({"path": "b.bimcraft", "name": "B"}));
        run(&mut s, "save", json!({"path": project}));
        let mut again = Session::new();
        let reply = run(&mut again, "open", json!({"path": project}));
        assert!(reply.get("links_not_loaded").is_none(), "{reply}");
        assert_eq!(walls(&seen(&again.model)).len(), 1 + 1 + 2, "each instance of a, and b");
        std::fs::remove_file(&a).unwrap();
        let mut lost = Session::new();
        let reply = run(&mut lost, "open", json!({"path": project}));
        assert_eq!(
            reply["links_not_loaded"],
            json!([{"name": "A", "error": reply["links_not_loaded"][0]["error"]}, {"name": "A again", "error": reply["links_not_loaded"][1]["error"]}]),
            "{reply}"
        );
        assert_eq!(walls(&seen(&lost.model)).len(), 2, "b loads");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_link_is_kept_by_its_path_and_read_again_when_the_project_opens() {
        let d = dir("file");
        let (arch, project) = (d.join("arch.bimcraft"), d.join("project.bimcraft"));
        let mut other = Session::new();
        run(&mut other, "wall", json!({"points": [[0, 0], [8000, 0]]}));
        run(&mut other, "save", json!({"path": arch}));
        let mut s = Session::new();
        run(&mut s, "save", json!({"path": project}));
        // A relative path is read from the project's folder, and kept as it was given.
        run(&mut s, "link", json!({"path": "arch.bimcraft", "name": "Arch"}));
        run(&mut s, "save", json!({"path": project}));
        let text = crate::bimc::read_to_string(&project).unwrap();
        assert!(
            text.contains("arch.bimcraft") && !text.contains("\"loaded\"") && !text.contains("\"Wall\""),
            "the file holds the path alone"
        );
        let mut again = Session::new();
        let reply = run(&mut again, "open", json!({"path": project}));
        assert!(reply.get("links_not_loaded").is_none(), "{reply}");
        assert_eq!(walls(&seen(&again.model)).len(), 1);
        // The file moves away: the link is there and draws nothing; the project still checks.
        std::fs::remove_file(&arch).unwrap();
        let mut lost = Session::new();
        let reply = run(&mut lost, "open", json!({"path": project}));
        assert_eq!(reply["links_not_loaded"][0]["name"], "Arch", "{reply}");
        assert!(walls(&seen(&lost.model)).is_empty());
        assert_eq!(lost.model.check(), Ok(()));
        // Back again, and read again.
        run(&mut other, "save", json!({"path": arch}));
        let r = run(&mut lost, "reload", json!({}));
        assert_eq!(r["reloaded"], json!(["Arch"]), "{r}");
        assert_eq!(walls(&seen(&lost.model)).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reload_reads_a_changed_file_and_only_for_links() {
        let path = architect("reload");
        let mut s = Session::new();
        let id = run(&mut s, "link", json!({"path": path}))["id"].as_u64().unwrap();
        assert_eq!(walls(&seen(&s.model)).len(), 4);
        let mut bigger = Session::new();
        run(&mut bigger, "open", json!({"path": path}));
        run(&mut bigger, "wall", json!({"points": [[0, 0], [0, -3000]]}));
        run(&mut bigger, "save", json!({"path": path}));
        run(&mut s, "reload", json!({"id": id}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(walls(&seen(&s.model)).len(), 5);
        let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id);
        assert_eq!(wall, None);
        let level = s.model.levels()[0].0;
        assert!(s.execute("reload", &json!({"id": level})).unwrap_err().contains("not a link"));
    }

    #[test]
    fn a_link_moves_and_turns_with_the_commands_that_move_and_turn() {
        let path = architect("moved");
        let mut s = Session::new();
        let id = run(&mut s, "link", json!({"path": path}))["id"].as_u64().unwrap();
        let _ = std::fs::remove_file(&path);
        run(&mut s, "move", json!({"ids": [id], "by": [500, 700]}));
        let Some(Element::Link(l)) = s.model.elements.get(id) else { panic!() };
        assert_eq!(l.at, P2(500.0, 700.0));
        run(&mut s, "modify", json!({"id": id, "at": [0, 0], "angle": 180}));
        let corner = walls(&seen(&s.model)).iter().map(|(_, w)| w.start).fold(P2(0.0, 0.0), |a, b| P2(a.0.min(b.0), a.1.min(b.1)));
        assert_eq!((corner.0.round(), corner.1.round()), (-8000.0, -6000.0), "turned half way round");
        run(&mut s, "undo", json!({}));
        run(&mut s, "delete", json!({"ids": [id]}));
        assert!(walls(&seen(&s.model)).is_empty());
        run(&mut s, "undo", json!({}));
        assert_eq!(walls(&seen(&s.model)).len(), 4, "undo brings the link back with what it read");
    }

    #[test]
    fn what_cant_be_a_link_is_refused() {
        let path = architect("refused");
        let mut s = Session::new();
        assert!(s.execute("link", &json!({})).unwrap_err().contains("`path`"));
        assert!(s.execute("link", &json!({"path": "/nowhere/x.bimcraft"})).is_err());
        run(&mut s, "link", json!({"path": path, "name": "A"}));
        assert!(s.execute("link", &json!({"path": path, "name": "A"})).unwrap_err().contains("already named"));
        assert!(s.execute("link", &json!({"path": path, "name": "B", "angle": 1e9})).unwrap_err().contains("angle"));
        assert!(s.execute("link", &json!({"path": path, "name": "C", "at": [1e12, 0]})).is_err());
        let _ = std::fs::remove_file(&path);
        // The project that is itself a link, and the project that is not a project at all.
        assert_eq!(s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Link(_))).count(), 1);
        let junk = std::env::temp_dir().join(format!("bimcraft-link-junk-{}.bimcraft", std::process::id()));
        std::fs::write(&junk, "not a project").unwrap();
        assert!(s.execute("link", &json!({"path": junk})).is_err());
        let _ = std::fs::remove_file(&junk);
    }

    #[test]
    fn a_linked_project_s_own_links_are_not_followed() {
        let inner = architect("inner");
        let mut mid = Session::new();
        run(&mut mid, "link", json!({"path": inner}));
        let outer_path = std::env::temp_dir().join(format!("bimcraft-link-mid-{}.bimcraft", std::process::id()));
        run(&mut mid, "save", json!({"path": outer_path}));
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": outer_path}));
        let _ = (std::fs::remove_file(&inner), std::fs::remove_file(&outer_path));
        assert!(walls(&seen(&s.model)).is_empty(), "the link of a link draws nothing");
    }

    #[test]
    fn a_pick_snaps_to_what_a_link_builds() {
        use crate::snap::{self, Kind, Reach, Snaps};
        let path = architect("snap");
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path, "at": [1000, 0]}));
        let _ = std::fs::remove_file(&path);
        let level = s.model.levels()[0].0;
        let reach = Reach { point: 300.0, line: 300.0 };
        // The linked box's corner is at (9000, 0) here: a pick near it lands on it, which the project alone can't do.
        let near = P2(9060.0, 40.0);
        let own = snap::snap(&s.model, level, near, reach, &[], false, &Snaps::default());
        let found = snap::snap(&seen(&s.model), level, near, reach, &[], false, &Snaps::default());
        assert_eq!((own.kind, found.kind), (Kind::Free, Kind::Endpoint), "{own:?} {found:?}");
        assert_eq!(found.at, P2(9000.0, 0.0));
    }

    #[test]
    fn the_render_command_shows_a_link_in_plans_and_in_3d() {
        let path = architect("render");
        let mut bare = Session::new();
        let without = run(&mut bare, "render", json!({"view": "Level 1", "width": 400, "height": 300}));
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        let with = run(&mut s, "render", json!({"view": "Level 1", "width": 400, "height": 300}));
        assert_ne!(with["pngBase64"], without["pngBase64"], "the linked walls are in the picture");
        let three_d = run(&mut s, "render", json!({"view": "3D", "width": 300, "height": 200}));
        let three_d_bare = run(&mut bare, "render", json!({"view": "3D", "width": 300, "height": 200}));
        assert_ne!(three_d["pngBase64"], three_d_bare["pngBase64"]);
    }

    #[test]
    fn a_recovered_project_reads_its_links_from_where_the_project_lives() {
        let (d, elsewhere) = (dir("recover"), dir("backups"));
        let (arch, project, backup) = (d.join("arch.bimcraft"), d.join("project.bimcraft"), elsewhere.join("backup.bimcraft"));
        let mut other = Session::new();
        run(&mut other, "wall", json!({"points": [[0, 0], [8000, 0]]}));
        run(&mut other, "save", json!({"path": arch}));
        let mut s = Session::new();
        run(&mut s, "save", json!({"path": project}));
        run(&mut s, "link", json!({"path": "arch.bimcraft"}));
        run(&mut s, "autosave", json!({"path": backup}));
        let mut back = Session::new();
        run(&mut back, "recover", json!({"path": backup, "project": project}));
        assert_eq!(walls(&seen(&back.model)).len(), 1, "the backup's folder has no arch.bimcraft; the project's has");
        let _ = (std::fs::remove_dir_all(&d), std::fs::remove_dir_all(&elsewhere));
    }

    #[test]
    fn what_a_link_shown_as_an_underlay_builds_lies_under_what_the_project_draws() {
        use crate::render::{self, View};
        let path = architect("under");
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[1000, 1000], [7000, 1000]]}));
        run(&mut s, "link", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        let view = View { angle: 0.0, scale: 0.08, cx: 4000.0, cy: 3000.0, width: 800, height: 600 };
        let level = s.model.levels()[0].0;
        let name = s.model.link_types.keys().next().unwrap().clone();
        run(&mut s, "graphics", json!({"view": level, "links": {name: {"underlay": true}}}));
        let d = render::draw(&seen(&s.model), level, view);
        let first_own = d.owners.iter().position(|o| o.is_some_and(|id| !is_linked(id)));
        let last_linked = d.owners.iter().rposition(|o| o.is_some_and(is_linked));
        assert!(first_own.is_some() && last_linked.is_some());
        assert!(last_linked < first_own, "the link's {last_linked:?} comes before the project's {first_own:?}");
    }

    #[test]
    fn a_line_keeps_its_pen_when_a_link_goes_under_the_projects() {
        use crate::pen::Pen;
        use crate::render::{Drawing, Rgb, View};
        let mut d = Drawing::new(View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: 10, height: 10 });
        d.own(Some(7));
        d.stroke(vec![(0.0, 0.0), (1.0, 1.0)], Pen::CUT, Rgb(0, 0, 0), None, false);
        d.own(Some(LINKED));
        d.stroke(vec![(2.0, 2.0), (3.0, 3.0)], Pen::PROJECTION, Rgb(0, 0, 0), None, false);
        d.underlay(LINKED);
        d.linked_under();
        assert_eq!(d.owners, [Some(LINKED), Some(7)]);
        assert_eq!(d.pens, [Some(Pen::PROJECTION), Some(Pen::CUT)], "each line's pen goes with it");
    }

    #[test]
    fn a_link_brings_no_detail_lines_or_regions_into_the_projects_views() {
        use crate::render::{self, View};
        let mut other = Session::new();
        run(&mut other, "wall", json!({"points": [[0, 0], [8000, 0]]}));
        run(&mut other, "detail_line", json!({"points": [[0, 500], [6000, 500]]}));
        let square: Vec<Value> =
            [[[0, 1000], [3000, 1000]], [[3000, 1000], [3000, 3000]], [[3000, 3000], [0, 3000]], [[0, 3000], [0, 1000]]]
                .into_iter()
                .map(|l| json!(l))
                .collect();
        run(&mut other, "filled_region", json!({"sketch": square, "type": "Masking"}));
        let path = std::env::temp_dir().join(format!("bimcraft-link-detail-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut other, "save", json!({"path": path}));
        let mut s = Session::new();
        run(&mut s, "link", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        let seen = seen(&s.model);
        let kinds: Vec<&str> = seen.elements.iter().filter(|(id, _)| is_linked(**id)).map(|(_, e)| e.category()).collect();
        assert!(kinds.contains(&"wall"), "its walls come in: {kinds:?}");
        assert!(!kinds.contains(&"line") && !kinds.contains(&"region"), "its annotation stays in it: {kinds:?}");
        // A masking region of the link's would hide this project's wall.
        run(&mut s, "wall", json!({"points": [[500, 1500], [2500, 1500]]}));
        let view = View { angle: 0.0, scale: 0.08, cx: 3000.0, cy: 1500.0, width: 600, height: 400 };
        let level = s.model.levels()[0].0;
        let d = render::draw(&seen, level, view);
        let linked_fills = d
            .prims
            .iter()
            .zip(&d.owners)
            .filter(|(p, o)| matches!(p, render::Prim::Fill { color, .. } if *color == render::PAPER) && o.is_some_and(is_linked))
            .count();
        assert_eq!(linked_fills, 0);
    }
}
