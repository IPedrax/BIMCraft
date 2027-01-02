//! Elements of another project brought into this one, as Revit's Insert from File: those asked for, and what they point at
//! that this project hasn't. An element keeps its id where this project has none of it, else gets the next; it keeps its
//! GUID, unless this project has an element of that GUID already (the same project inserted into itself, or a copy of it),
//! when it is a copy, and a copy is a new element with a new GUID. What the inserted elements point at among themselves
//! follows them; what they point at that this project has (by GUID, or a level of the same name not asked for) they point
//! at here. A whole file can reuse compatible levels and brings its library even without elements. A type, material or
//! family this project has by GUID is its own, whatever it's called here; one it has only by name is this project's;
//! one it hasn't comes in, with its GUID. A project parameter is
//! the exception: what a parameter means is in its values, so one of a name taken here by another GUID comes in apart, as
//! `name 2`, unless `same_parameters` says it's the same; and only the parameters what comes in uses come along.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::graphics;
use crate::ids::LINKED;
use crate::library::{Entry, Kind};
use crate::model::{Element, Guid, Id, Level, Model, ProjectParameter};
use crate::phasing;
use crate::progress::Progress;

/// What an insert made.
#[derive(Debug, Default, PartialEq)]
pub struct Inserted {
    /// Each element brought in: its id in the other project, and its id here.
    pub ids: BTreeMap<Id, Id>,
    /// The elements here that are copies, with a GUID of their own, because this project had theirs.
    pub copies: Vec<Id>,
    /// The types, families, materials, pictures and parameters brought in, each with its GUID, as `what: name`.
    pub library: Vec<String>,
    /// What was left off an element, and why.
    pub left_out: Vec<String>,
    /// The parameters that go by another name here: what they're called there, and here.
    pub parameters: BTreeMap<String, String>,
}

/// Elements `ids` of `from` (all of them when none), and what they point at that `to` hasn't, brought into `to`. Unchecked:
/// the engine checks the model after the command.
pub fn insert(to: &mut Model, from: &Model, ids: &[Id]) -> Result<Inserted, String> {
    insert_as(to, from, ids, false, &BTreeSet::new(), None)
}

/// [`insert`], the parameters named in `same` taken for this project's of that name, whatever their GUIDs. `progress` counts the
/// elements as they come in, and its Cancel stops it there: `to` is then left half done, for the engine to put back.
pub fn insert_with(
    to: &mut Model,
    from: &Model,
    ids: &[Id],
    same: &BTreeSet<String>,
    progress: Option<&Progress>,
) -> Result<Inserted, String> {
    insert_as(to, from, ids, false, same, progress)
}

/// [`insert_with`], where with `linked` every element comes in under an id from [`LINKED`] up, which is how a view tells it from
/// the project's own.
pub(crate) fn insert_as(
    to: &mut Model,
    from: &Model,
    ids: &[Id],
    linked: bool,
    same: &BTreeSet<String>,
    progress: Option<&Progress>,
) -> Result<Inserted, String> {
    if linked {
        to.next_id = to.next_id.max(LINKED);
    }
    let asked: Vec<Id> = if ids.is_empty() { from.elements.keys().copied().collect() } else { ids.to_vec() };
    if let Some(missing) = asked.iter().find(|id| !from.elements.contains_key(**id)) {
        return Err(format!("the other project has no element {missing}"));
    }
    // A project has one project's information: the other's stays behind where this one has its own.
    let has_info = to.project_info().is_some();
    let mut asked: Vec<Id> =
        asked.into_iter().filter(|id| !(has_info && matches!(from.elements.get(*id), Some(Element::ProjectInfo(_))))).collect();
    let whole = ids.is_empty() && !linked;
    let levels_here: HashMap<&str, (Guid, f64)> =
        to.levels().into_iter().map(|(id, l)| (l.name.as_str(), (to.guid(id), l.elevation))).collect();
    let mut instead: HashMap<Guid, Guid> = HashMap::new();
    if whole {
        let kept: BTreeSet<Guid> = from
            .elements
            .values()
            .filter_map(|e| match e {
                Element::Viewport(v) => Some(v.view),
                Element::PlanView(v) if v.primary => Some(v.level),
                _ => None,
            })
            .collect();
        asked.retain(|&id| {
            let (Some(l), Some(g)) = (from.level(id), from.elements.guid(id)) else { return true };
            if let Some(&(here, elevation)) = levels_here.get(l.name.as_str())
                && elevation == l.elevation
                && !to.elements.contains_key(g)
                && !kept.contains(&g)
                && *l == Level::new(l.name.clone(), l.elevation)
            {
                instead.insert(g, here);
                false
            } else {
                true
            }
        });
    }
    // What's asked, and what it points at that this project hasn't, and so on.
    let mut take: BTreeSet<Id> = asked.iter().copied().collect();
    let mut todo = asked.clone();
    while let Some(id) = todo.pop() {
        for g in from.elements.get(id).map(needs).unwrap_or_default() {
            let Some(rid) = from.elements.id(g) else { continue };
            if take.contains(&rid) || to.elements.contains_key(g) || instead.contains_key(&g) {
                continue;
            }
            if !whole
                && let Some(l) = from.level(rid)
                && let Some(&(here, _)) = levels_here.get(l.name.as_str())
            {
                instead.insert(g, here);
                continue;
            }
            take.insert(rid);
            todo.push(rid);
        }
    }
    let mut out = Inserted::default();
    // An element whose GUID this project has is a copy: a GUID of its own, none of those given out already.
    let mut given: HashSet<Guid> = instead.values().copied().collect();
    for &id in &take {
        let Some(g) = from.elements.guid(id) else { continue };
        if to.elements.contains_key(g) {
            let mut fresh = to.elements.fresh();
            while !given.insert(fresh) {
                fresh = to.elements.fresh();
            }
            instead.insert(g, fresh);
        }
    }
    // A shared nested instance's element is named by its host's GUID and its path (T6b): one whose host comes in as a copy
    // is the copy's, so what holds it (a tag) follows it there.
    for &id in &take {
        if let (Some(Element::Nested(n)), Some(g)) = (from.elements.get(id), from.elements.guid(id)) {
            let host = instead.get(&n.host).copied().unwrap_or(n.host);
            let derived = crate::nested_elements::guid_of(host, &n.path);
            if derived != g {
                instead.insert(g, derived);
            }
        }
    }
    let drawing = if !linked && !ids.is_empty() { drawing_library(to, from, &take) } else { None };
    let wanted = drawing.as_ref().map(|(wanted, _)| wanted);
    let scope = match &drawing {
        Some((_, types)) => Scope::Drawing(types),
        None if ids.is_empty() => Scope::Whole,
        None => Scope::Elements,
    };
    let mut renames = bring_library(to, from, ids.is_empty() || !take.is_empty(), wanted, &mut out)?;
    let param_renames = bring_parameters(to, from, &take, &[], scope, same, &mut out)?;
    settle_values(to, from, &mut renames, &param_renames, scope, &mut out);
    let mut names = Names::of(to, whole);
    // Keep an explicit cut or join only when both elements come along.
    let coming: BTreeSet<Guid> = take.iter().filter_map(|id| from.elements.guid(*id)).collect();
    if let Some(p) = progress {
        p.stage("Inserting elements", take.len() as u64);
    }
    for &id in &take {
        if let Some(p) = progress {
            p.check()?;
            p.step(1);
        }
        let (Some(e), Some(g)) = (from.elements.get(id), from.elements.guid(id)) else { continue };
        let mut e = e.clone();
        if !matches!(e, Element::Wall(_))
            && let Some(cuts) = e.void_cuts_mut()
        {
            cuts.retain(|g| coming.contains(g));
        }
        if let Some(list) = e.joined_by_mut() {
            list.retain(|g| coming.contains(g));
        }
        crate::fills::lock::copied(&mut e, |g| coming.contains(g).then_some(*g));
        if let Element::Component(c) = &mut e {
            c.in_box = c.in_box.filter(|b| coming.contains(&b.of));
        }
        e.refs_mut(&mut |r| {
            if let Some(n) = instead.get(r) {
                *r = *n;
            }
        });
        if let Element::Schedule(sc) = &mut e {
            second_standard(to, sc, &mut names);
        }
        names.free(&mut e, whole);
        // While it still names its family as `from` does.
        crate::names::own_values(&mut e, &from.families, &mut |kind, name| {
            if let Some(n) = renames.get(&(kind.clone(), name.clone())) {
                *name = n.clone();
            }
        });
        e.lib_refs_mut(&mut |kind, name| {
            if let Some(n) = renames.get(&(kind.clone(), name.clone())) {
                *name = n.clone();
            }
        });
        // A family's own parameter of that name is its family's, and stays as it is.
        let theirs = |n: &str| e_family_holds(from, id, n);
        let moves: Vec<(&String, &String)> = param_renames.iter().filter(|(o, _)| !theirs(o)).collect();
        // Through names no value holds, so that two that swap don't land on one another.
        for (i, (old, _)) in moves.iter().enumerate() {
            crate::parameters::rename_values(&mut e, old, &format!("\u{1}{i}"));
        }
        for (i, (_, new)) in moves.iter().enumerate() {
            crate::parameters::rename_values(&mut e, &format!("\u{1}{i}"), new);
        }
        if let Element::DetailLine(l) = &mut e {
            out.library.extend(crate::revisions::bring(to, from, l).map(|r| format!("revision: {r}")));
        }
        if let Element::RevisionCloud(c) = &mut e {
            out.library.extend(crate::revisions::bring_one(to, from, c.revision).map(|r| format!("revision: {r}")));
            // Views limit where a cloud shows. Keep that limit even when none of those views come along.
            if let Some(views) = &mut c.views {
                *views = views
                    .iter()
                    .filter_map(|g| {
                        let here = instead.get(g).copied().unwrap_or(*g);
                        (coming.contains(g) || to.revision_view(here)).then_some(here)
                    })
                    .collect();
            }
        }
        if let Element::Sheet(sh) = &mut e {
            out.library.extend(crate::revisions::bring_ticked(to, from, &mut sh.revisions).into_iter().map(|r| format!("revision: {r}")));
        }
        let mut left = phasing_here(to, &mut e);
        left.extend(values_here(to, from, id, &mut e));
        let taken = to.elements.contains_key(id) || to.library.get(id).is_some();
        let new = if linked || taken || id < crate::model::FIRST_ID { to.fresh_id() } else { id };
        let guid = instead.get(&g).copied().unwrap_or(g);
        to.elements.insert_as(new, guid, e)?;
        to.next_id = to.next_id.max(new + 1);
        out.left_out.extend(left.into_iter().map(|why| format!("element {new}: {why}")));
        if guid != g {
            out.copies.push(new);
        }
        out.ids.insert(id, new);
    }
    // A component or a door or a window of a family this project has otherwise (by name, with its own GUID) stands by this
    // project's family: moved by the difference of their origins, so it stays where it stood there (O1).
    let mut moved = Vec::new();
    for (&there, &here) in &out.ids {
        let (Some(a), Some(b)) =
            (from.elements.get(there).and_then(Model::placed_family), to.elements.get(here).and_then(Model::placed_family))
        else {
            continue;
        };
        if let (Some(fa), Some(fb)) = (from.families.get(a), to.families.get(b)) {
            let (oa, ob) = (fa.origin(), fb.origin());
            if oa != ob {
                moved.push((here, std::array::from_fn::<f64, 3, _>(|k| ob[k] - oa[k])));
            }
        }
    }
    for (id, by) in moved {
        to.instance_origin_moved(id, by);
    }
    crate::classification::keynotes::tags::bring(to, from);
    crate::parts::settle_layers(to, from, &out.ids);
    tidy_graphics(to);
    Ok(out)
}

/// The library entries to bring, by kind and name.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub entries: BTreeSet<(Kind, String)>,
    /// Those of them that come in beside one the project has, as `name 2`.
    pub beside: BTreeSet<(Kind, String)>,
}

/// A selection made up entirely of drafting views and their annotation needs just the definitions the drawing uses.
/// Follow the same names we rewrite on the way in, including group members and the symbols inside families.
fn drawing_library(to: &Model, from: &Model, take: &BTreeSet<Id>) -> Option<(Wanted, BTreeSet<Guid>)> {
    let drafting = |e: &Element| matches!(e, Element::DraftingView(_));
    let mut todo = BTreeSet::new();
    for &id in take {
        let e = from.elements.get(id)?;
        if !drafting(e) && !from.annotation_plan(e).and_then(|g| from.elements.get(g)).is_some_and(drafting) {
            return None;
        }
        let mut add = |kind: &Kind, name: &mut String| {
            todo.insert((kind.clone(), name.clone()));
        };
        let mut copy = e.clone();
        crate::names::own_values(&mut copy, &from.families, &mut add);
        copy.lib_refs_mut(&mut add);
    }
    let mut wanted = Wanted::default();
    let mut types = BTreeSet::new();
    let mut definitions = from.clone();
    while let Some((kind, name)) = todo.pop_first() {
        if !wanted.entries.insert((kind.clone(), name.clone())) {
            continue;
        }
        let Some(guid) = from.library.guid(&kind, &name) else { continue };
        if matches!(kind, Kind::FamilyType | Kind::Type(_) | Kind::Material) {
            types.insert(guid);
        }
        // Keep the entry for GUID renames. A definition we reuse here needs none of the other project's dependencies.
        if to.library.by_guid(guid).is_some()
            || (to.library.id(&kind, &name).is_some() && !matches!(kind, Kind::DetailGroup | Kind::ModelGroup))
            || matches!(kind, Kind::Parameter | Kind::Dictionary)
        {
            continue;
        }
        definitions.entry_names_mut(&kind, &name, &mut |k, n| {
            todo.insert((k.clone(), n.clone()));
        });
    }
    // A photo in a type parameter belongs to that type. Walking the entire parameter would bring every type's photos.
    for p in from.parameters.values() {
        for (g, v) in &p.type_values {
            if types.contains(g)
                && let Some(id) = crate::photos::id_of(v)
            {
                wanted.entries.insert((Kind::Picture, id.to_owned()));
            }
        }
    }
    Some((wanted, types))
}

/// The library entries `wanted` of `from` that `to` hasn't, brought into it with no element, as [`insert`] brings a whole
/// library, with the values project parameters give the types that came in. What each goes by here, where it differs.
pub(crate) fn insert_entries(to: &mut Model, from: &Model, wanted: &Wanted) -> Result<(Inserted, Renames), String> {
    let mut out = Inserted::default();
    let had: BTreeSet<Guid> = to.library.entries().map(|(_, e)| e.guid).collect();
    let mut renames = bring_library(to, from, true, Some(wanted), &mut out)?;
    let came: Vec<(Guid, String)> = from
        .library
        .entries()
        .filter(|(_, e)| !had.contains(&e.guid) && to.library.by_guid(e.guid).is_some())
        .filter_map(|(_, e)| match &e.kind {
            Kind::Type(c) => Some((e.guid, c.clone())),
            Kind::FamilyType => {
                let family = wanted.entries.iter().find(|(k, n)| *k == Kind::Family && e.name.starts_with(&format!("{n}: ")))?;
                Some((e.guid, crate::family::category_name(from.families.get(&family.1)?.category)))
            }
            _ => None,
        })
        .collect();
    let guids = came.iter().map(|(g, _)| *g).collect();
    let scope = Scope::Entries(&guids);
    let param_renames = bring_parameters(to, from, &BTreeSet::new(), &came, scope, &BTreeSet::new(), &mut out)?;
    settle_values(to, from, &mut renames, &param_renames, scope, &mut out);
    Ok((out, renames))
}

/// Which parameter values can come along. A matching material outside the drawing must not import a parameter or
/// have its values renamed just because both projects started with the same materials.
#[derive(Clone, Copy)]
enum Scope<'a> {
    Whole,
    Elements,
    Drawing(&'a BTreeSet<Guid>),
    Entries(&'a BTreeSet<Guid>),
}

impl Scope<'_> {
    fn material(self, from: &Model, name: &str) -> bool {
        match self {
            Self::Drawing(types) => from.library.guid(&Kind::Material, name).is_some_and(|g| types.contains(&g)),
            _ => true,
        }
    }
}

/// The values of project parameters that what came in holds, under the names the parameters have here (`params`, which join
/// `renames`): the materials' and the types' within `scope`. What has none here stays behind.
fn settle_values(
    to: &mut Model,
    from: &Model,
    renames: &mut Renames,
    params: &BTreeMap<String, String>,
    scope: Scope<'_>,
    out: &mut Inserted,
) {
    for (name, x) in &mut to.materials {
        if scope.material(from, name) && from.materials.get(name).is_some_and(|y| y.parameters == x.parameters) {
            for (old, new) in params {
                if let Some(v) = x.parameters.remove(old) {
                    x.parameters.insert(new.clone(), v);
                }
            }
        }
    }
    crate::materials::tidy(to);
    for (old, new) in params {
        renames.insert((Kind::Parameter, old.clone()), new.clone());
    }
    let only = match scope {
        Scope::Drawing(types) | Scope::Entries(types) => Some(types),
        Scope::Whole | Scope::Elements => None,
    };
    bring_type_values(to, from, renames, only, &mut out.left_out);
}

/// Only drafting views explicitly selected in Insert from File bring their drawing. A view found later by following
/// a note or a reference callout must not pull in its other annotations. As in Duplicate View, ownership excludes viewports.
pub(crate) fn include_drafting_contents(from: &Model, ids: &mut Vec<Id>) {
    let views: BTreeSet<Guid> =
        ids.iter().copied().filter(|&id| matches!(from.elements.get(id), Some(Element::DraftingView(_)))).map(|id| from.guid(id)).collect();
    if views.is_empty() {
        return;
    }
    let explicit: BTreeSet<Id> = ids.iter().copied().collect();
    ids.extend(from.elements.iter().filter_map(|(&id, e)| {
        let owner = from.annotation_plan(e)?;
        (views.contains(&owner) && !explicit.contains(&id)).then_some(id)
    }));
}

/// What `e` can't be without: what it points at, but the elements its view's graphics override and what Join Geometry cuts
/// it with (T23), which are left behind.
fn needs(e: &Element) -> Vec<Guid> {
    let mut overridden: BTreeSet<Guid> = graphics::graphics_of_element(e).map(|g| g.elements.keys().copied().collect()).unwrap_or_default();
    // Nor does it need the levels whose heads it draws otherwise.
    overridden.extend(crate::level_heads::of_element(e).into_iter().flat_map(|h| h.keys().copied()));
    let has_cuts = !matches!(e, Element::Wall(_)) && e.void_cuts().is_some_and(|cuts| !cuts.is_empty());
    if e.joined_by().is_empty() && !has_cuts && !crate::fills::lock::locked(e) {
        return e.refs().into_iter().filter(|g| !overridden.contains(g)).collect();
    }
    // What it is joined to it still needs where it points at that element otherwise too (a wall attached to a floor).
    let mut bare = e.clone();
    crate::fills::lock::copied(&mut bare, |_| None);
    if has_cuts && let Some(cuts) = bare.void_cuts_mut() {
        cuts.clear();
    }
    if let Some(list) = bare.joined_by_mut() {
        list.clear();
    }
    bare.refs().into_iter().filter(|g| !overridden.contains(g)).collect()
}

/// The names each library entry `from` names goes by here, where they differ: `(kind, name there)` to the name here.
pub(crate) type Renames = HashMap<(Kind, String), String>;

/// The library entries of `from` that `to` hasn't: types, materials, pictures, families, project parameters, line patterns
/// and line styles come along,
/// each with its GUID. An entry this project has by GUID is its own, under the name it has here (the names in what comes in
/// follow); one it has by name, with another GUID, is this project's. What comes in names entries by the names returned. With
/// `wanted`, only those entries come.
fn bring_library(to: &mut Model, from: &Model, bring: bool, wanted: Option<&Wanted>, out: &mut Inserted) -> Result<Renames, String> {
    let mut renames = Renames::new();
    if !bring {
        return Ok(renames);
    }
    let mut copied = Vec::new();
    for (_, e) in from.library.entries() {
        // Parameters, and the dictionaries they came from, go by what uses them (`bring_parameters`).
        if matches!(e.kind, Kind::Parameter | Kind::Dictionary) {
            continue;
        }
        let entry = (e.kind.clone(), e.name.clone());
        if wanted.is_some_and(|w| !w.entries.contains(&entry)) {
            continue;
        }
        let beside = wanted.is_some_and(|w| w.beside.contains(&entry));
        if let Some((_, here)) = to.library.by_guid(e.guid).filter(|_| !beside) {
            if here.kind == e.kind && here.name != e.name {
                renames.insert((e.kind.clone(), e.name.clone()), here.name.clone());
            }
            continue;
        }
        // A group's places are in its own type's members, never another's: a group type whose name this project has for
        // another comes in apart, as `name 2`.
        let name = match to.library.id(&e.kind, &e.name) {
            None => e.name.clone(),
            Some(_) if beside || matches!(e.kind, Kind::DetailGroup | Kind::ModelGroup) => {
                (2..).map(|k| format!("{} {k}", e.name)).find(|n| to.library.id(&e.kind, n).is_none()).unwrap_or_default()
            }
            Some(_) => continue,
        };
        if !copy_definition(to, from, &e.kind, &e.name, &name) {
            continue;
        }
        bring_group_revisions(to, from, &e.kind, &name, out);
        if name != e.name {
            renames.insert((e.kind.clone(), e.name.clone()), name.clone());
        }
        let id = to.fresh_library_id();
        // One brought in beside the project's own of that GUID is another entry.
        let guid = if to.library.by_guid(e.guid).is_some() { to.elements.fresh() } else { e.guid };
        to.library.insert(id, Entry { kind: e.kind.clone(), name: name.clone(), guid })?;
        out.library.push(format!("{}: {}", e.kind.label(), name));
        copied.push((e.kind.clone(), name));
    }
    // Toposolid types aren't entries of the library yet, so they come by name alone.
    let toposolid = Kind::Type("toposolid".into());
    for name in from.types.toposolid.keys() {
        let asked = wanted.is_none_or(|w| w.entries.contains(&(toposolid.clone(), name.clone())));
        if asked && !to.types.toposolid.contains_key(name) && copy_definition(to, from, &toposolid, name, name) {
            out.library.push(format!("{}: {name}", toposolid.label()));
            copied.push((toposolid.clone(), name.clone()));
        }
    }
    // A family that came in brings its types and parameters, with their GUIDs.
    let came: BTreeSet<String> = copied.iter().filter(|(k, _)| *k == Kind::Family).map(|(_, n)| n.clone()).collect();
    for (_, e) in from.library.entries().filter(|(_, e)| matches!(e.kind, Kind::FamilyType | Kind::FamilyParameter)) {
        let of = came.iter().any(|f| e.name.starts_with(&format!("{f}: ")));
        if of && to.library.id(&e.kind, &e.name).is_none() && to.library.by_guid(e.guid).is_none() {
            let id = to.fresh_library_id();
            to.library.insert(id, Entry { kind: e.kind.clone(), name: e.name.clone(), guid: e.guid })?;
        }
    }
    // A creeper type's plant, where this project's family of that name hasn't it.
    let creeper = Kind::Type("creeper".into());
    // What came in names what it's made of (materials, pictures, patterns, profiles) as this project does.
    let here = |kind: &Kind, name: &mut String| {
        if let Some(n) = renames.get(&(kind.clone(), name.clone())) {
            *name = n.clone();
        }
    };
    for (kind, name) in copied {
        // By the names it has there, before it takes this project's.
        let plant = to.types.creeper.get(&name).filter(|_| kind == creeper);
        let plant = plant.map(|t| (t.family.clone(), t.type_name.clone()));
        to.entry_names_mut(&kind, &name, &mut |k, n| here(k, n));
        if let Some(plant) = plant {
            crate::site::creeper::bring_plant(to, from, &name, &plant, &here)?;
        }
    }
    Ok(renames)
}

/// Whether the family element `id` of `from` is of has a parameter `name`, which makes its value of `name` the family's.
fn e_family_holds(from: &Model, id: Id, name: &str) -> bool {
    from.elements
        .get(id)
        .and_then(Element::family)
        .and_then(|(f, _)| from.families.get(f))
        .is_some_and(|f| f.parameters.iter().any(|q| q.name == name))
}

/// The project parameters of `from` that the elements `take` and the types `types` (each with its category) use (all of them, for a whole project), brought into `to`: by
/// GUID first, so one renamed here or there is still itself; one of a name taken by another GUID kept apart, unless `same`
/// names it. A parameter that's here takes on the categories what comes in holds it for. What each goes by here, where it
/// differs.
fn bring_parameters(
    to: &mut Model,
    from: &Model,
    take: &BTreeSet<Id>,
    types: &[(Guid, String)],
    scope: Scope<'_>,
    same: &BTreeSet<String>,
    out: &mut Inserted,
) -> Result<BTreeMap<String, String>, String> {
    let whole = matches!(scope, Scope::Whole);
    // Links run this for every model they draw: one with no parameters has nothing to bring.
    if from.parameters.is_empty() {
        if whole {
            for t in from.key_tables.keys() {
                crate::key_tables::bring(to, from, t, None, None, &[], &mut out.library)?;
            }
        }
        return Ok(BTreeMap::new());
    }
    // What's used, and the categories of what holds a value of each.
    let mut used: BTreeSet<String> = if whole { from.parameters.keys().cloned().collect() } else { BTreeSet::new() };
    let mut holders: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for &id in take {
        let Some(e) = from.elements.get(id) else { continue };
        // A type parameter comes along with an element whose type has a value of it.
        if let Some(g) = crate::parameters::type_guid(from, e) {
            for (name, _) in from.parameters.iter().filter(|(_, p)| p.type_values.contains_key(&g)) {
                used.insert(name.clone());
                holders.entry(name.clone()).or_default().insert(e.category().to_string());
            }
        }
        for name in e.params().into_iter().flat_map(|p| p.keys()) {
            if from.parameters.contains_key(name) && !e_family_holds(from, id, name) {
                used.insert(name.clone());
                holders.entry(name.clone()).or_default().insert(e.category().to_string());
            }
        }
        let mut copy = e.clone();
        copy.lib_refs_mut(&mut |kind, name| {
            if *kind == Kind::Parameter && from.parameters.contains_key(name.as_str()) {
                used.insert(name.clone());
            }
        });
        if let Element::Schedule(sc) = e {
            for text in sc.fields.iter().filter_map(|f| f.formula.as_ref()) {
                used.extend(from.parameters.keys().filter(|n| crate::schedule::formula::reads(text, n)).cloned());
            }
        }
    }
    for (g, category) in types {
        for (name, _) in from.parameters.iter().filter(|(_, p)| p.type_values.contains_key(g)) {
            used.insert(name.clone());
            holders.entry(name.clone()).or_default().insert(category.clone());
        }
    }
    // A material that came in brings the parameters it holds values of.
    for (n, x) in &from.materials {
        if scope.material(from, n) && to.materials.get(n).is_some_and(|y| y.parameters == x.parameters) {
            if let Some(g) = from.library.guid(&Kind::Material, n) {
                for (name, _) in from.parameters.iter().filter(|(_, p)| p.type_values.contains_key(&g)) {
                    used.insert(name.clone());
                    holders.entry(name.clone()).or_default().insert(crate::materials::CATEGORY.to_string());
                }
            }
            for name in x.parameters.keys().filter(|k| from.parameters.contains_key(*k)) {
                used.insert(name.clone());
                holders.entry(name.clone()).or_default().insert(crate::materials::CATEGORY.to_string());
            }
        }
    }
    // What each is here: itself by GUID, or one that is the same; else the free name it will come in under.
    let mut plan: BTreeMap<&String, (Option<String>, String)> = BTreeMap::new();
    let mut free_names: BTreeSet<String> = BTreeSet::new();
    for name in &used {
        let Some(p) = from.parameters.get(name) else { continue };
        let guid = from.library.guid(&Kind::Parameter, name);
        let known = guid.and_then(|g| match to.library.by_guid(g) {
            Some((_, e)) if e.kind == Kind::Parameter => Some(e.name.clone()),
            _ => to.parameters.iter().find(|(_, q)| q.same_as.contains(&g)).map(|(n, _)| n.clone()),
        });
        // A pick of the name here, from the table that is the same one here, picks what it does.
        let same_pick = to.parameters.get(name).is_some_and(|q| {
            q.scope == p.scope && p.table.as_ref().is_some_and(|t| q.table == Some(crate::key_tables::goes_by(to, from, t)))
        });
        let here = known.or_else(|| {
            let q = to.parameters.get_mut(name).filter(|_| same_pick || same.contains(name))?;
            if let Some(g) = guid.filter(|g| !q.same_as.contains(g)) {
                q.same_as.push(g);
            }
            Some(name.clone())
        });
        // New here, under its name if that's free.
        let free = std::iter::once(name.clone())
            .chain((2..).map(|i| format!("{name} {i}")))
            .find(|n| !to.parameters.contains_key(n) && !free_names.contains(n))
            .unwrap_or_else(|| name.clone());
        if here.is_none() {
            free_names.insert(free.clone());
        }
        plan.insert(name, (here, free));
    }
    // The picks as they will be, for a table's columns to be tried beside them.
    let mut coming: BTreeMap<String, Vec<(String, ProjectParameter)>> = BTreeMap::new();
    for (name, (here, free)) in &plan {
        let Some(p) = from.parameters.get(*name) else { continue };
        let Some(t) = &p.table else { continue };
        let n = here.as_ref().unwrap_or(free);
        let mut q = match here.as_ref().and_then(|n| to.parameters.get(n)) {
            Some(q) => q.clone(),
            None => ProjectParameter {
                table: Some(crate::key_tables::goes_by(to, from, t)),
                type_values: Default::default(),
                same_as: Vec::new(),
                ..p.clone()
            },
        };
        q.categories.extend(holders.get(*name).into_iter().flatten().filter(|c| !q.categories.contains(c)).cloned().collect::<Vec<_>>());
        if let Some(table) = q.table.clone() {
            coming.entry(table).or_default().push((n.clone(), q));
        }
    }
    let picks = |table: &str| coming.get(table).map_or(&[][..], Vec::as_slice);
    if whole {
        for t in from.key_tables.keys() {
            let there = crate::key_tables::goes_by(to, from, t);
            crate::key_tables::bring(to, from, t, None, None, picks(&there), &mut out.library)?;
        }
    }
    let mut renames = BTreeMap::new();
    for name in &used {
        let Some(p) = from.parameters.get(name) else { continue };
        let Some((here, free)) = plan.get(name).cloned() else { continue };
        let guid = from.library.guid(&Kind::Parameter, name);
        // The rows of its table that what comes in picks.
        let keys: BTreeSet<String> = match &p.table {
            Some(_) => take
                .iter()
                .filter_map(|id| from.elements.get(*id))
                .filter_map(|e| crate::parameters::value_of(from, e, name, p)?.as_str().map(String::from))
                .collect(),
            None => BTreeSet::new(),
        };
        let here = match here {
            Some(n) => {
                // It picks from its table here, which gains the rows it needs.
                if let (Some(t), Some(ours)) = (&p.table, to.parameters.get(&n).and_then(|q| q.table.clone()))
                    && !(whole && ours == crate::key_tables::goes_by(to, from, t))
                {
                    crate::key_tables::bring(to, from, t, Some(&keys), Some(&ours), picks(&ours), &mut out.library)?;
                }
                n
            }
            None => {
                let mut copy = p.clone();
                copy.same_as.clear();
                if let Some(t) = &p.table {
                    let there = crate::key_tables::goes_by(to, from, t);
                    if !whole {
                        crate::key_tables::bring(to, from, t, Some(&keys), None, picks(&there), &mut out.library)?;
                    }
                    copy.table = Some(there);
                }
                // Its values are its types', which come in with what's inserted ([`bring_type_values`]).
                copy.type_values.clear();
                if let Some(d) = copy.dictionary.clone() {
                    match from.dictionaries.get(&d) {
                        Some(r) => {
                            to.dictionaries.entry(d.clone()).or_insert_with(|| r.clone());
                            if let Some(g) = from.library.guid(&Kind::Dictionary, &d)
                                && to.library.id(&Kind::Dictionary, &d).is_none()
                                && to.library.by_guid(g).is_none()
                            {
                                let id = to.fresh_library_id();
                                to.library.insert(id, Entry { kind: Kind::Dictionary, name: d, guid: g })?;
                            }
                        }
                        None => copy.dictionary = None,
                    }
                }
                to.parameters.insert(free.clone(), copy);
                if let Some(g) = guid.filter(|g| to.library.by_guid(*g).is_none()) {
                    let id = to.fresh_library_id();
                    to.library.insert(id, Entry { kind: Kind::Parameter, name: free.clone(), guid: g })?;
                }
                out.library.push(format!("{}: {free}", Kind::Parameter.label()));
                free
            }
        };
        if let Some(q) = to.parameters.get_mut(&here) {
            for c in holders.get(name).into_iter().flatten() {
                if !q.categories.contains(c) {
                    q.categories.push(c.clone());
                }
            }
            q.categories.sort();
        }
        if here != *name {
            out.parameters.insert(name.clone(), here.clone());
            renames.insert(name.clone(), here);
        }
    }
    Ok(renames)
}

/// The values of type parameters of `from`, set on the types they're on as `to` has them. A type's GUID may differ here, so a
/// type is found by its name, after `renames`; of `only` those types, by their GUIDs there, where given. A parameter that is
/// an instance one here takes none, and says so.
fn bring_type_values(to: &mut Model, from: &Model, renames: &Renames, only: Option<&BTreeSet<Guid>>, why: &mut Vec<String>) {
    to.sync_library();
    for (name, p) in from.parameters.iter().filter(|(_, p)| !p.type_values.is_empty()) {
        let here = renames.get(&(Kind::Parameter, name.clone())).unwrap_or(name).clone();
        for (g, v) in p.type_values.iter().filter(|(g, _)| only.is_none_or(|o| o.contains(g))) {
            let Some((_, entry)) = from.library.by_guid(*g) else { continue };
            let there = renames.get(&(entry.kind.clone(), entry.name.clone())).unwrap_or(&entry.name);
            let Some(type_here) = to.library.guid(&entry.kind, there) else { continue };
            let Some(q) = to.parameters.get_mut(&here) else { continue };
            if q.scope != crate::model::Scope::Type {
                why.push(format!("`{here}` is an instance parameter here, so type `{there}`'s value {v} was left off"));
            } else if q.holds(v) && crate::key_tables::picks_row(&to.key_tables, q, v) {
                let mut v = v.clone();
                if let Some(id) = crate::photos::id_mut(&mut v)
                    && let Some(n) = renames.get(&(Kind::Picture, id.clone()))
                {
                    id.clone_from(n);
                }
                q.type_values.entry(type_here).or_insert(v);
            }
        }
    }
}

/// The values `e` holds that its parameter here can't hold, taken off it; why, for each. (The kind there and here can differ
/// even by GUID: each project keeps its copy of the definition.)
fn values_here(to: &Model, from: &Model, id: Id, e: &mut Element) -> Vec<String> {
    let names: Vec<String> = e.params().into_iter().flat_map(|p| p.keys().cloned()).collect();
    let mut why = Vec::new();
    for name in names {
        let Some(q) = to.parameters.get(&name) else { continue };
        if e_family_holds(from, id, &name) {
            continue;
        }
        let Some(params) = e.params_mut() else { continue };
        if q.scope == crate::model::Scope::Type {
            if let Some(v) = params.remove(&name) {
                why.push(format!("`{name}` is a type parameter here, so its value {v} was left off"));
            }
            continue;
        }
        if params.get(&name).is_some_and(|v| !q.holds(v) || !crate::key_tables::picks(to, q, v))
            && let Some(v) = params.remove(&name)
        {
            why.push(format!("`{name}` holds {} here, so its value {v} was left off", crate::parameters::kind_word(q.kind)));
        }
    }
    why
}

/// The revisions of the clouds in group type `name`, just brought into `to`, come along as a cloud's own do.
fn bring_group_revisions(to: &mut Model, from: &Model, kind: &Kind, name: &str, out: &mut Inserted) {
    let of = |m: &Model| match kind {
        Kind::DetailGroup => m.detail_groups.get(name).cloned(),
        Kind::ModelGroup => m.model_groups.get(name).cloned(),
        _ => None,
    };
    let Some(mut group) = of(to) else { return };
    let mut clouds = false;
    for member in &mut group.members {
        if let Element::DetailLine(l) = &mut member.element
            && l.revision.is_some()
        {
            clouds = true;
            out.library.extend(crate::revisions::bring(to, from, l).map(|r| format!("revision: {r}")));
        }
    }
    if clouds {
        let groups = if *kind == Kind::DetailGroup { &mut to.detail_groups } else { &mut to.model_groups };
        groups.insert(name.to_string(), group);
    }
}

/// Entry `kind` `name` of `from`, put in `to` as it is there, as `as_name`: whether it was one to put.
pub(crate) fn copy_definition(to: &mut Model, from: &Model, kind: &Kind, name: &str, as_name: &str) -> bool {
    fn one<T: Clone>(to: &mut BTreeMap<String, T>, from: Option<&BTreeMap<String, T>>, (name, as_name): (&str, &str)) -> bool {
        from.and_then(|f| f.get(name)).map(|v| to.insert(as_name.to_string(), v.clone())).is_some()
    }
    let name = (name, as_name);
    let (t, f) = (&mut to.types, &from.types);
    match kind {
        Kind::Type(c) => match c.as_str() {
            "wall" => one(&mut t.wall, Some(&f.wall), name),
            "floor" | "hardscape" => one(&mut t.floor, Some(&f.floor), name),
            "toposolid" => one(&mut t.toposolid, Some(&f.toposolid), name),
            "soffit" => one(&mut t.soffit, Some(&f.soffit), name),
            "ceiling" => one(&mut t.ceiling, Some(&f.ceiling), name),
            "roof" => one(&mut t.roof, Some(&f.roof), name),
            "door" => one(&mut t.door, Some(&f.door), name),
            "window" => one(&mut t.window, Some(&f.window), name),
            "column" => one(&mut t.column, Some(&f.column), name),
            "structuralcolumn" => one(&mut t.structural_column, Some(&f.structural_column), name),
            "footing" => one(&mut t.footing, Some(&f.footing), name),
            "railing" => one(&mut t.railing, Some(&f.railing), name),
            "room" => one(&mut t.room, Some(&f.room), name),
            "sheet" => one(&mut t.sheet, Some(&f.sheet), name),
            "stair" => one(&mut t.stair, Some(&f.stair), name),
            "ramp" => one(&mut t.ramp, Some(&f.ramp), name),
            "curtainpanel" => one(&mut t.curtain_panel, Some(&f.curtain_panel), name),
            "mullion" => one(&mut t.mullion, Some(&f.mullion), name),
            "cornermullion" => one(&mut t.corner_mullion, Some(&f.corner_mullion), name),
            "fascia" => one(&mut t.fascia, Some(&f.fascia), name),
            "gutter" => one(&mut t.gutter, Some(&f.gutter), name),
            "downspout" => one(&mut t.downspout, Some(&f.downspout), name),
            "creeper" => one(&mut t.creeper, Some(&f.creeper), name),
            "framing" => one(&mut t.framing, Some(&f.framing), name),
            "framingsystem" => one(&mut t.framing_system, Some(&f.framing_system), name),
            "truss" => one(&mut t.truss, Some(&f.truss), name),
            run => one(t.runs.entry(run.to_string()).or_default(), f.runs.get(run), name),
        },
        Kind::Material => one(&mut to.materials, Some(&from.materials), name),
        Kind::Picture => one(&mut to.images, Some(&from.images), name),
        Kind::Cloud => one(&mut to.clouds, Some(&from.clouds), name),
        Kind::Cad => one(&mut to.cads, Some(&from.cads), name),
        Kind::Family => one(&mut to.families, Some(&from.families), name),
        Kind::Parameter => one(&mut to.parameters, Some(&from.parameters), name),
        Kind::LinePattern => one(&mut to.line_patterns, Some(&from.line_patterns), name),
        Kind::LineStyle => one(&mut to.line_styles, Some(&from.line_styles), name),
        Kind::FillPattern => one(&mut to.fill_patterns, Some(&from.fill_patterns), name),
        Kind::FilledRegionType => one(&mut to.region_types, Some(&from.region_types), name),
        Kind::DetailGroup => one(&mut to.detail_groups, Some(&from.detail_groups), name),
        Kind::ModelGroup => one(&mut to.model_groups, Some(&from.model_groups), name),
        Kind::TextType => one(&mut to.text_types, Some(&from.text_types), name),
        Kind::ViewportType => one(&mut to.viewport_types, Some(&from.viewport_types), name),
        Kind::LinkType => one(&mut to.link_types, Some(&from.link_types), name),
        Kind::ReinforcementPreset => one(&mut to.reinforcement, Some(&from.reinforcement), name),
        Kind::DimensionType => one(&mut to.dimension_types, Some(&from.dimension_types), name),
        Kind::SpotCoordinateType => one(&mut to.spot_coordinate_types, Some(&from.spot_coordinate_types), name),
        Kind::SpotElevationType => one(&mut to.spot_elevation_types, Some(&from.spot_elevation_types), name),
        Kind::LevelType => one(&mut to.level_types, Some(&from.level_types), name),
        Kind::SectionType => one(&mut to.section_types, Some(&from.section_types), name),
        Kind::ElevationType => one(&mut to.elevation_types, Some(&from.elevation_types), name),
        Kind::GridType => one(&mut to.grid_types, Some(&from.grid_types), name),
        Kind::Voltage => one(&mut to.voltages, Some(&from.voltages), name),
        // Which set sheets read is the project's own to say.
        Kind::AreaSet => from
            .area_sets
            .get(name.0)
            .map(|set| to.area_sets.insert(as_name.to_string(), crate::areas::AreaSet { sheet: false, ..set.clone() }))
            .is_some(),
        Kind::AreaType => one(&mut to.area_types, Some(&from.area_types), name),
        Kind::DistributionSystem => one(&mut to.distribution_systems, Some(&from.distribution_systems), name),
        Kind::WireType => one(&mut to.wire_types, Some(&from.wire_types), name),
        Kind::TitleBlock => one(&mut to.title_blocks, Some(&from.title_blocks), name),
        Kind::Standard => match from.standards.get(name.0) {
            Some(definition) => {
                let mut definition = definition.clone();
                definition.name = name.1.to_string();
                definition.name_owned_types(name.1);
                to.standards.insert(name.1.to_string(), definition);
                true
            }
            None => false,
        },
        Kind::PrintSet => one(&mut to.print_sets, Some(&from.print_sets), name),
        Kind::PublishSet => one(&mut to.publish_sets, Some(&from.publish_sets), name),
        Kind::RevisionNumbering => one(&mut to.revision_numberings, Some(&from.revision_numberings), name),
        Kind::RevisionSystem => one(&mut to.revision_systems, Some(&from.revision_systems), name),
        Kind::BrowserScheme => one(&mut to.browser_schemes, Some(&from.browser_schemes), name),
        Kind::Dictionary => one(&mut to.dictionaries, Some(&from.dictionaries), name),
        Kind::TagType => one(&mut to.tag_types, Some(&from.tag_types), name),
        Kind::Classification => {
            let put = one(&mut to.classification.tables, Some(&from.classification.tables), name);
            // A link's keynotes come as this project's own: the link stays where it was.
            if let Some(t) = to.classification.tables.get_mut(name.1).filter(|t| t.link.is_some()) {
                t.link = None;
                t.items.iter_mut().for_each(|i| i.change = None);
            }
            put
        }
        _ => false,
    }
}

/// The phases and the design option `e` holds that this project hasn't, taken off it: it is made in the first phase, in no
/// option, unless this project has them. Why, for each.
fn phasing_here(to: &Model, e: &mut Element) -> Vec<String> {
    let Some(params) = e.params_mut() else { return Vec::new() };
    let mut why = Vec::new();
    for key in [phasing::CREATED, phasing::DEMOLISHED] {
        if let Some(p) = params.get(key).and_then(|v| v.as_str()).filter(|p| !to.phases.iter().any(|q| q == p)).map(String::from) {
            params.remove(key);
            why.push(format!("`{key}` {p} isn't a phase of this project"));
        }
    }
    if let Some(o) = params.get(phasing::OPTION).and_then(|v| v.as_str()).filter(|o| !phasing::option_exists(to, o)).map(String::from) {
        params.remove(phasing::OPTION);
        why.push(format!("`{}` {o} isn't a design option of this project", phasing::OPTION));
    }
    why
}

/// The names and numbers that must differ, taken: a level's or a view's name, a grid's, a reference plane's, a sheet's number,
/// a section's, an elevation's and a callout's.
pub(crate) struct Names {
    views: BTreeSet<String>,
    grids: BTreeSet<String>,
    sheets: BTreeSet<String>,
    scope_boxes: BTreeSet<String>,
    planes: BTreeSet<String>,
    sections: BTreeSet<String>,
    elevations: BTreeSet<String>,
    callouts: BTreeSet<String>,
    links: BTreeSet<String>,
}

impl Names {
    pub(crate) fn of(m: &Model, whole: bool) -> Names {
        let none = BTreeSet::new;
        let mut n = Names {
            views: none(),
            grids: none(),
            sheets: none(),
            scope_boxes: none(),
            planes: none(),
            sections: none(),
            elevations: none(),
            callouts: none(),
            links: none(),
        };
        for (id, e) in &m.elements {
            if whole && let Element::Level(l) = e {
                n.views.insert(l.name.clone());
            }
            match e {
                Element::Section(v) => n.sections.extend(v.number.clone()),
                Element::Elevation(v) => n.elevations.extend(v.number.clone()),
                Element::DetailView(v) => n.callouts.extend(Some(v.number.clone()).filter(|k| !k.trim().is_empty())),
                _ => {}
            }
            match e {
                Element::Grid(g) => n.grids.insert(g.name.clone()),
                Element::ScopeBox(b) => n.scope_boxes.insert(b.name.clone()),
                Element::Sheet(sh) => n.sheets.insert(sh.number.clone()),
                Element::RefPlane(p) => n.planes.insert(p.name.clone()),
                Element::Link(l) => n.links.insert(l.name.clone()),
                _ => m.view_name(*id).is_some_and(|v| n.views.insert(v.to_string())),
            };
        }
        // The standard schedules are views before they're elements.
        n.views.extend(crate::schedule::VIEWS.iter().map(|(_, name)| m.language.word(name).to_string()));
        n
    }

    /// `e` named or numbered apart from what's taken (`names::next_name`), and its name taken. A level and its plan get a ` 2`, ` 3`…
    /// after their name: `Level 1` counted on would read as a storey up.
    fn free(&mut self, e: &mut Element, whole: bool) {
        self.free_number(e);
        let level = matches!(e, Element::Level(_)) || matches!(e, Element::PlanView(v) if v.primary);
        let (name, taken) = match e {
            Element::Level(l) => (&mut l.name, &mut self.views),
            Element::PlanView(v) if whole || !v.primary => (&mut v.name, &mut self.views),
            // A reference callout goes by the name of the view it opens, and a reference section by its section's.
            Element::DetailView(v) if v.target.is_none() => (&mut v.name, &mut self.views),
            Element::Section(v) | Element::Elevation(v) if v.target.is_none() => (&mut v.name, &mut self.views),
            Element::View3D(v) => (&mut v.name, &mut self.views),
            Element::Schedule(sc) => (&mut sc.name, &mut self.views),
            Element::PanelSchedule(v) => (&mut v.name, &mut self.views),
            Element::RebarDetail(v) => (&mut v.name, &mut self.views),
            Element::ColumnSchedule(v) => (&mut v.name, &mut self.views),
            Element::DraftingView(v) => (&mut v.name, &mut self.views),
            Element::Grid(g) => (&mut g.name, &mut self.grids),
            Element::ScopeBox(b) => (&mut b.name, &mut self.scope_boxes),
            Element::Sheet(sh) => (&mut sh.number, &mut self.sheets),
            Element::Link(l) => (&mut l.name, &mut self.links),
            // Any number of planes have no name.
            Element::RefPlane(p) if !p.name.is_empty() => (&mut p.name, &mut self.planes),
            _ => return,
        };
        if !level {
            *name = crate::names::next_name(name, taken);
        } else if taken.contains(name.as_str()) {
            let base = name.clone();
            *name = (2..).map(|n| format!("{base} {n}")).find(|n| !taken.contains(n)).unwrap_or_default();
        }
        taken.insert(name.clone());
    }

    /// A section, an elevation or a callout whose number is taken given the next, in a callout's name too.
    pub(crate) fn free_number(&mut self, e: &mut Element) {
        let (number, taken) = match e {
            Element::Section(v) => (v.number.as_mut(), &mut self.sections),
            Element::Elevation(v) => (v.number.as_mut(), &mut self.elevations),
            Element::DetailView(v) if !v.number.trim().is_empty() => {
                let free = crate::names::next_like(&v.number, &self.callouts);
                self.callouts.insert(free.clone());
                v.renumber(free);
                return;
            }
            _ => return,
        };
        if let Some(number) = number {
            *number = crate::names::next_like(number, taken);
            taken.insert(number.clone());
        }
    }

    /// `e`, a copy made in its own project, named and numbered as the next of what it is a copy of: a reference plane, a camera
    /// or a callout by its name, those and a section or an elevation by their numbers.
    pub(crate) fn next(&mut self, e: &mut Element) {
        self.free_number(e);
        let (name, taken) = match e {
            Element::RefPlane(p) if !p.name.is_empty() => (&mut p.name, &mut self.planes),
            Element::View3D(v) => (&mut v.name, &mut self.views),
            Element::DetailView(v) if v.target.is_none() => (&mut v.name, &mut self.views),
            Element::Link(l) => {
                l.name = crate::link::free(&l.name, |n| self.links.contains(n));
                self.links.insert(l.name.clone());
                return;
            }
            _ => return,
        };
        *name = crate::names::next_name(name, taken);
        taken.insert(name.clone());
    }
}

/// `sc`, a schedule coming in, no longer its category's standard where the project has that one: an ordinary schedule beside
/// it, and numbered, since every language's name of the standard one means that.
fn second_standard(to: &Model, sc: &mut crate::model::Schedule, names: &mut Names) {
    let named = crate::schedule::builtin(Some(&sc.name), None);
    let of = if sc.standard { Some(sc.category()) } else { named.map(|(of, _)| of.to_string()) };
    if of.is_some_and(|of| crate::schedule::standard_id(to, &of).is_some()) {
        sc.standard = false;
        if named.is_some() {
            names.views.insert(sc.name.clone());
        }
    }
}

/// Each view's overrides of elements the project hasn't, dropped: what an inserted view overrode that wasn't brought in.
fn tidy_graphics(m: &mut Model) {
    let heads: Vec<(Id, BTreeSet<Guid>)> = m
        .elements
        .iter()
        .filter_map(|(&view, e)| {
            let levels = crate::level_heads::of_element(e)?.keys();
            let missing: BTreeSet<Guid> = levels.copied().filter(|guid| m.elements.guid(*guid) != Some(*guid)).collect();
            (!missing.is_empty()).then_some((view, missing))
        })
        .collect();
    for (view, missing) in heads {
        if let Some(e) = m.elements.get_mut(view) {
            crate::level_heads::forget(e, &missing);
        }
    }
    let repairs: Vec<_> = m
        .elements
        .iter()
        .filter_map(|(&view, e)| {
            let g = graphics::graphics_of_element(e)?;
            // A numeric placeholder may resolve by ID. Only the element's stored GUID counts here.
            let missing: BTreeSet<Guid> = g
                .elements
                .keys()
                .copied()
                .chain(g.linework.iter().map(|line| line.element))
                .chain(g.links.instances.keys().copied())
                .filter(|guid| m.elements.guid(*guid) != Some(*guid))
                .collect();
            (!missing.is_empty()).then_some((view, missing))
        })
        .collect();
    for (view, missing) in repairs {
        if let Some(g) = m.elements.get_mut(view).and_then(graphics::graphics_mut) {
            for guid in &missing {
                g.elements.remove(guid);
            }
            g.linework.retain(|line| !missing.contains(&line.element));
            g.links.forget(&[], &missing);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::engine::Session;
    use crate::library::Kind;
    use crate::model::{Element, FIRST_ID, Guid};
    use crate::view_range::Base;

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    /// A box of walls with a door, saved to a file of its own: the session and the path.
    fn saved(name: &str) -> (Session, String) {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        run(&mut s, "door", json!({"at": [2000, 0]}));
        run(&mut s, "grid", json!({"start": [-1000, 3000], "end": [9000, 3000]}));
        let path = std::env::temp_dir().join(format!("bimcraft-insert-{name}-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        (s, path)
    }

    fn guids(s: &Session) -> Vec<Guid> {
        s.model.elements.with_guids().map(|(_, g, _)| g).collect()
    }

    /// Insert > Import IFC: an IFC's elements come into the project as its own, as from a project of ours. The file's project
    /// information (its IfcProject) stays behind: the project has its own, and only one.
    #[test]
    fn an_ifc_comes_in_with_its_elements_and_the_projects_information_stays_its_own() {
        let mut a = Session::new();
        run(&mut a, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        run(&mut a, "project_info", json!({"name": "Tower", "client": "Owner"}));
        let path = std::env::temp_dir().join(format!("bimcraft-insert-ifc-{}.ifc", std::process::id()));
        std::fs::write(&path, crate::ifc::export(&a.model)).unwrap();
        let mut s = Session::new();
        let level_here = s.model.guid(FIRST_ID);
        run(&mut s, "project_info", json!({"client": "Here"}));
        let r = run(&mut s, "insert", json!({"path": path.to_string_lossy()}));
        let _ = std::fs::remove_file(&path);
        let levels: Vec<Guid> =
            s.model.elements.values().filter_map(|e| if let Element::Wall(w) = e { Some(w.level) } else { None }).collect();
        assert_eq!(levels, vec![level_here; 4], "{r}");
        assert!(!s.model.levels().iter().any(|(_, l)| l.name == "Level 1 2"));
        assert_eq!(s.model.project_info().map(|(_, i)| i.client.as_str()), Some("Here"));
        assert_eq!(s.model.elements.values().filter(|e| matches!(e, Element::ProjectInfo(_))).count(), 1);
        assert_eq!(s.model.check(), Ok(()));
        // Into a project with none, the file's comes too: it had nothing else to say.
        let path = std::env::temp_dir().join(format!("bimcraft-insert-ifc2-{}.ifc", std::process::id()));
        std::fs::write(&path, crate::ifc::export(&a.model)).unwrap();
        let mut s = Session::new();
        run(&mut s, "insert", json!({"path": path.to_string_lossy()}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(s.model.project_info().map(|(_, i)| i.client.as_str()), Some("Owner"));
        assert_eq!(s.model.check(), Ok(()));
    }

    #[test]
    fn a_file_inserted_into_itself_comes_in_as_copies_with_new_ids_and_new_guids_pointing_at_each_other() {
        let (mut s, path) = saved("self");
        let before = guids(&s);
        let n = s.model.elements.len();
        let r = run(&mut s, "insert", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(s.model.elements.len(), 2 * n, "all of it, again");
        let ids = r["ids"].as_object().unwrap();
        assert_eq!(ids.len(), n);
        // Every id was taken, so each came in under a new one past the last; every GUID was here, so each is a copy.
        for (there, here) in ids {
            assert!(here.as_u64().unwrap() > there.parse::<u64>().unwrap() && here.as_u64().unwrap() >= FIRST_ID + n as u64);
        }
        assert_eq!(r["copies"].as_array().unwrap().len(), n);
        let after = guids(&s);
        assert!(before.iter().all(|g| after.contains(g)), "the originals keep theirs");
        // The copied door is in the copied wall, which stands on the copied level, renamed apart.
        let door = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Door(_))).map(|(id, _)| *id).max().unwrap();
        let Some(Element::Door(d)) = s.model.elements.get(door) else { panic!() };
        let wall = s.model.wall(d.host).unwrap();
        assert!(!before.contains(&d.host) && !before.contains(&wall.level));
        assert_eq!(s.model.level(wall.level).unwrap().name, "Level 1 2");
        assert_eq!(s.model.check(), Ok(()));
        run(&mut s, "undo", json!({}));
        assert_eq!(s.model.elements.len(), n, "one undo step");
    }

    #[test]
    fn elements_of_another_project_keep_their_guids_take_new_ids_where_taken_and_stand_on_levels_of_the_same_name() {
        let (other, path) = saved("other");
        let mut s = Session::new();
        let level_here = s.model.guid(FIRST_ID);
        // Both projects number from 100000: this one's ids are taken.
        for x in 0..6 {
            run(&mut s, "grid", json!({"start": [x * 1000, -9000], "end": [x * 1000, -8000]}));
        }
        let door = other.model.elements.iter().find(|(_, e)| matches!(e, Element::Door(_))).map(|(id, _)| *id).unwrap();
        let r = run(&mut s, "insert", json!({"path": path, "ids": [door]}));
        // The door brings its wall, which stands on Level 1: this project's.
        assert_eq!(r["ids"].as_object().unwrap().len(), 2, "{r}");
        assert_eq!(r["copies"], json!([]));
        let here = r["ids"][door.to_string()].as_u64().unwrap();
        assert_ne!(here, door, "its id was taken");
        assert_eq!(s.model.guid(here), other.model.guid(door), "a GUID is the element's for good");
        let Some(Element::Door(d)) = s.model.elements.get(here).cloned() else { panic!() };
        assert_eq!(s.model.wall(d.host).unwrap().level, level_here);
        assert_eq!(s.model.levels().len(), 2, "no level came in");
        assert!(s.model.check().is_ok());
        // Inserted again, the grid is here already: a copy, with a GUID of its own, named apart (as the first was, from
        // this project's grids).
        let grid = other.model.elements.iter().find(|(_, e)| matches!(e, Element::Grid(_))).map(|(id, _)| *id).unwrap();
        let name_there = match other.model.elements.get(grid) {
            Some(Element::Grid(g)) => g.name.clone(),
            _ => panic!(),
        };
        let first = run(&mut s, "insert", json!({"path": path, "ids": [grid]}))["ids"][grid.to_string()].as_u64().unwrap();
        let again = run(&mut s, "insert", json!({"path": path, "ids": [grid]}));
        let _ = std::fs::remove_file(&path);
        let copy = again["ids"][grid.to_string()].as_u64().unwrap();
        assert_eq!(again["copies"], json!([copy]));
        assert_eq!(s.model.guid(first), other.model.guid(grid));
        assert_ne!(s.model.guid(copy), s.model.guid(first));
        let name = |id| match s.model.elements.get(id) {
            Some(Element::Grid(g)) => g.name.clone(),
            _ => panic!(),
        };
        assert!(name(first).starts_with(&name_there) && name(copy).starts_with(&name_there) && name(copy) != name(first));
    }

    /// A drafting view and `n` lines in it, saved to a file of its own: the path, and the ids of them all.
    fn many_lines(name: &str, n: usize) -> (String, Vec<u64>) {
        let mut s = Session::new();
        let view = run(&mut s, "drafting_view", json!({"name": "Bank", "scale": 10}))["id"].as_u64().unwrap();
        let line = run(&mut s, "detail_line", json!({"view": view, "start": [0, 0], "end": [100, 0]}));
        let line = line["id"].as_u64().or_else(|| line["ids"][0].as_u64()).unwrap();
        let (like, mut ids) = (s.model.elements.get(line).unwrap().clone(), vec![view, line]);
        let m = std::sync::Arc::make_mut(&mut s.model);
        ids.extend((1..n).map(|_| m.insert(like.clone())));
        let path = std::env::temp_dir().join(format!("bimcraft-insert-{name}-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut s, "save", json!({"path": path}));
        (path, ids)
    }

    /// A list of elements is as long as what its file holds, past the 10,000 a drawing's points stop at, and one named twice
    /// counts once. All of it is one step to undo.
    #[test]
    fn a_selection_of_more_than_ten_thousand_elements_comes_in_as_one_step() {
        let n = crate::model::MAX_POINTS + 50;
        let (path, ids) = many_lines("many", n);
        let mut s = Session::new();
        let before = s.model.elements.len();
        let twice: Vec<u64> = ids.iter().chain(&ids).copied().collect();
        let r = run(&mut s, "insert", json!({"path": path, "ids": twice}));
        assert_eq!(r["ids"].as_object().unwrap().len(), n + 1, "the view and its lines, each once");
        assert_eq!(s.model.elements.len(), before + n + 1);
        assert_eq!(r["copies"], json!([]));
        // Again, each is a copy, no two of one GUID.
        let r = run(&mut s, "insert", json!({"path": path, "ids": ids}));
        let _ = std::fs::remove_file(&path);
        assert_eq!(r["copies"].as_array().unwrap().len(), n + 1);
        assert_eq!(guids(&s).into_iter().collect::<std::collections::BTreeSet<_>>().len(), before + 2 * (n + 1));
        assert_eq!(s.model.check(), Ok(()));
        run(&mut s, "undo", json!({}));
        assert_eq!(s.model.elements.len(), before + n + 1, "the second is one step");
        run(&mut s, "undo", json!({}));
        assert_eq!(s.model.elements.len(), before, "and so is the first");
    }

    /// One element of the list that isn't in the file, and nothing of the rest comes in; nor does it when the insert is cancelled.
    #[test]
    fn a_large_insert_that_fails_or_is_cancelled_leaves_the_project_as_it_was() {
        let (path, mut ids) = many_lines("stopped", 40);
        let mut s = Session::new();
        let before = s.model.clone();
        // Cancelled from the first element on, halfway into the command: the file is read already.
        let from = crate::engine::read_project(std::path::Path::new(&path), None).unwrap();
        let progress = std::sync::Arc::new(crate::progress::Progress::new());
        progress.cancel();
        s.ready = Some((path.clone().into(), from.clone()));
        s.progress = Some(progress.clone());
        let e = s.execute("insert", &json!({"path": path, "ids": ids})).unwrap_err();
        assert!(e.ends_with(crate::progress::CANCELLED), "{e}");
        assert_eq!(progress.now().0, "Inserting elements");
        assert!(s.model.elements == before.elements, "nothing came in");
        s.progress = None;
        ids.push(5);
        assert!(s.execute("insert", &json!({"path": path, "ids": ids})).unwrap_err().contains("no element 5"));
        assert!(s.model.elements == before.elements, "nothing came in");
        ids.pop();
        // Let run, it counts them all.
        let progress = crate::progress::Progress::new();
        let _ = std::fs::remove_file(&path);
        let to = std::sync::Arc::make_mut(&mut s.model);
        super::insert_with(to, &from, &ids, &Default::default(), Some(&progress)).unwrap();
        assert_eq!(progress.now(), ("Inserting elements", Some(1.0)));
    }

    #[test]
    fn what_isnt_there_or_isnt_a_project_is_refused() {
        let mut s = Session::new();
        assert!(s.execute("insert", &json!({})).unwrap_err().contains("`path`"));
        assert!(s.execute("insert", &json!({"path": "/nowhere/x.bimcraft"})).is_err());
        let (_, path) = saved("missing");
        let e = s.execute("insert", &json!({"path": path, "ids": [5]})).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(e.contains("no element 5"), "{e}");
    }

    /// A whole file stands on this project's levels of the same name, as part of one does; a level of another name comes in.
    #[test]
    fn a_whole_file_stands_on_levels_of_the_same_name_and_brings_the_others() {
        let (mut other, path) = saved("whole");
        run(&mut other, "level", json!({"name": "Mezzanine", "elevation": 1500}));
        run(&mut other, "save", json!({"path": path}));
        let mut s = Session::new();
        let level_here = s.model.guid(FIRST_ID);
        let names = |s: &Session| s.model.levels().into_iter().map(|(_, l)| l.name.clone()).collect::<std::collections::BTreeSet<_>>();
        let mut want = names(&s);
        let r = run(&mut s, "insert", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        want.insert("Mezzanine".into());
        assert_eq!(names(&s), want, "{r}");
        let levels: Vec<Guid> =
            s.model.elements.values().filter_map(|e| if let Element::Wall(w) = e { Some(w.level) } else { None }).collect();
        assert_eq!(levels, vec![level_here; 4]);
        assert_eq!(r["copies"], json!([]));
        assert_eq!(s.model.check(), Ok(()));
    }

    fn insert_file(s: &mut Session, other: &mut Session) -> Result<Value, String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.bimc");
        run(other, "save", json!({"path": path}));
        s.execute("insert", &json!({"path": path}))
    }

    #[test]
    fn a_drafting_selection_brings_only_the_styles_and_families_its_drawing_needs() {
        let mut other = Session::new();
        let view = run(&mut other, "drafting_view", json!({"name": "Edge"}))["id"].clone();
        run(&mut other, "line_style", json!({"name": "Outline", "pen": 4}));
        run(&mut other, "line_style", json!({"name": "Spare", "pen": 1}));
        run(&mut other, "dimension_type", json!({"name": "Edge size", "like": crate::dims::DIAGONAL, "text_size": 3}));
        let line = run(&mut other, "detail_line", json!({"view": view, "style": "Outline", "start": [0, 0], "end": [400, 0]}));
        let dim = run(
            &mut other,
            "dimension",
            json!({"view": view, "kind": "linear", "orient": "horizontal", "at": [200, -100], "type": "Edge size",
                "refs": [{"id": line["id"], "point": "start"}, {"id": line["id"], "point": "end"}]}),
        );
        run(&mut other, "text_type", json!({"name": "Mark lettering", "like": "5mm", "bold": true}));
        run(
            &mut other,
            "family",
            json!({
                "name": "Mark", "category": "annotation", "types": {"A": {}},
                "symbols": [
                    {"line": [[0, 0], [10, 0]], "style": "Broken"},
                    {"text": {"at": [0, 5], "height": 3, "value": "A", "text_type": "Mark lettering"}},
                    {"fill": {"rings": [[[0, 0], [5, 0], [5, 5]]], "type": "Hatched"}}
                ],
                "line_patterns": {"Mark dash": [{"dash": 2}, {"space": 1}]},
                "line_styles": {"Broken": {"pen": 3, "pattern": "Mark dash"}},
                "fill_patterns": {"Stripes": {"target": "drafting", "lines": [{"angle": 45, "spacing": 2}]}},
                "region_types": {"Hatched": {"foreground": "Stripes"}}
            }),
        );
        let mark = run(&mut other, "annotation", json!({"view": view, "at": [0, 100], "family": "Mark"}));
        run(
            &mut other,
            "family",
            json!({"name": "Unused", "category": "annotation", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [5, 5]]}]}),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("details.bimc");
        run(&mut other, "save", json!({"path": path}));
        let selection = json!({"path": path, "ids": [view, line["id"], dim["id"], mark["id"]]});
        let mut s = Session::new();
        let r = run(&mut s, "insert", selection.clone());
        for (kind, name) in [
            (Kind::LineStyle, "Outline"),
            (Kind::DimensionType, "Edge size"),
            (Kind::Family, "Mark"),
            (Kind::LineStyle, "Broken"),
            (Kind::LinePattern, "Mark dash"),
            (Kind::TextType, "Mark lettering"),
            (Kind::FilledRegionType, "Hatched"),
            (Kind::FillPattern, "Stripes"),
        ] {
            let guid = other.model.library.guid(&kind, name).unwrap();
            assert_eq!(s.model.library.guid(&kind, name), Some(guid), "{name}: {r}");
        }
        assert!(!s.model.line_styles.contains_key("Spare") && !s.model.families.contains_key("Unused"), "{r}");
        assert_eq!(s.model.check(), Ok(()));

        let mut local = Session::new();
        run(&mut local, "line_style", json!({"name": "Broken", "pen": 6}));
        run(&mut local, "insert", selection);
        assert_eq!(local.model.line_styles["Broken"].pen.0, 6);
        assert!(!local.model.line_patterns.contains_key("Mark dash"));
        let mut whole = Session::new();
        run(&mut whole, "insert", json!({"path": path}));
        assert!(whole.model.line_styles.contains_key("Spare") && whole.model.families.contains_key("Unused"));
    }

    #[test]
    fn a_drafting_selection_leaves_other_views_pictures_behind() {
        let dir = tempfile::tempdir().unwrap();
        let mut other = Session::new();
        let [a, b] = [("First", 10), ("Second", 80)].map(|(name, red)| {
            let view = run(&mut other, "drafting_view", json!({"name": name}))["id"].clone();
            let path = dir.path().join(format!("{name}.png"));
            let pixel = tiny_skia::Pixmap::from_vec(vec![red, 0, 0, 255], tiny_skia::IntSize::from_wh(1, 1).unwrap()).unwrap();
            std::fs::write(&path, pixel.encode_png().unwrap()).unwrap();
            run(&mut other, "image", json!({"view": view, "path": path, "width": 100}))
        });
        let path = dir.path().join("pictures.bimc");
        run(&mut other, "save", json!({"path": path}));
        let mut s = Session::new();
        run(&mut s, "insert", json!({"path": path, "ids": [a["id"]]}));
        assert!(s.model.images.contains_key(a["picture"].as_str().unwrap()));
        assert!(!s.model.images.contains_key(b["picture"].as_str().unwrap()));
    }

    #[test]
    fn insert_project_revision_cloud_brings_its_revision_and_preserves_its_view_scope() {
        let mut other = Session::new();
        let revision = run(&mut other, "revision", json!({"description": "Lintel"}));
        let wall = run(&mut other, "wall", json!({"points": [[0, 0], [5000, 0]]}))["ids"][0].as_u64().unwrap();
        let view = run(&mut other, "duplicate_view", json!({"view": FIRST_ID, "name": "Lintel plan"}))["id"].as_u64().unwrap();
        let cloud = run(&mut other, "revision_cloud", json!({"hosts": [wall], "views": [FIRST_ID, view]}))["id"].as_u64().unwrap();
        run(&mut other, "revision", json!({"id": revision["id"], "issued": true}));
        let revision_guid = other.model.revisions[0].guid;

        let mut s = Session::new();
        let level = s.model.guid(FIRST_ID);
        run(&mut s, "revision", json!({"description": "Existing"}));
        let inserted = insert_file(&mut s, &mut other).unwrap();
        let cloud = s.model.project_cloud(inserted["ids"][cloud.to_string()].as_u64().unwrap()).unwrap();
        let wall = inserted["ids"][wall.to_string()].as_u64().unwrap();
        let view = inserted["ids"][view.to_string()].as_u64().unwrap();
        assert_eq!(cloud.revision, revision_guid);
        assert_eq!(cloud.hosts, [s.model.guid(wall)]);
        assert_eq!(cloud.views, Some([level, s.model.guid(view)].into()));
        let (_, imported) = s.model.revision(revision_guid).unwrap();
        assert_eq!(imported.description, "Lintel");
        assert!(!imported.issued);
        assert!(inserted["library"].as_array().unwrap().contains(&json!("revision: 2 - Lintel")));
        assert_eq!(s.model.check(), Ok(()));
    }

    #[test]
    fn whole_file_library_comes_in_without_any_elements() {
        let mut other = Session::new();
        let name = "Library Wall";
        run(&mut other, "type", json!({"category": "wall", "name": name, "thickness": 225}));
        let kind = Kind::Type("wall".into());
        let guid = other.model.library.guid(&kind, name).unwrap();
        let mut s = Session::new();
        let r = insert_file(&mut s, &mut other).unwrap();
        assert_eq!(r["ids"], json!({}));
        assert_eq!(r["copies"], json!([]));
        assert!(r["library"].as_array().unwrap().contains(&json!(format!("{}: {name}", kind.label()))), "{r}");
        assert_eq!(s.model.library.guid(&kind, name), Some(guid));
    }

    #[test]
    fn whole_file_keeps_levels_with_sheet_plans_or_primaries() {
        let cases = ["sheet", "primary"].map(|case| {
            let mut s = Session::new();
            let mut other = Session::new();
            let expected = [(&mut s, "Plan Here"), (&mut other, "Plan There")].map(|(project, name)| {
                let level = project.model.guid(FIRST_ID);
                let (kind, params, sheet) = if case == "sheet" {
                    let id = run(project, "sheet", json!({}))["id"].as_u64().unwrap();
                    ("place", json!({"sheet": id, "view": FIRST_ID}), Some(project.model.guid(id)))
                } else {
                    ("rename", json!({"level": FIRST_ID, "rename": name}), None)
                };
                let id = run(project, kind, params)["id"].as_u64().unwrap();
                (project.model.guid(id), level, sheet, name)
            });
            let inserted = insert_file(&mut s, &mut other);
            (case, s, expected, inserted)
        });
        for (case, s, expected, inserted) in cases {
            inserted.unwrap_or_else(|err| panic!("{case}: {err}"));
            for ((view, level, sheet, name), datum) in expected.into_iter().zip(["Level 1", "Level 1 2"]) {
                assert_eq!(s.model.level(level).unwrap().name, datum);
                match (s.model.elements.get(view), sheet) {
                    (Some(Element::Viewport(v)), Some(sheet)) => {
                        assert_eq!((v.view, v.sheet), (level, sheet));
                        assert!(s.model.sheet(sheet).is_some());
                    }
                    (Some(Element::PlanView(v)), None) => {
                        assert!(v.primary);
                        assert_eq!((v.level, v.name.as_str()), (level, name));
                    }
                    _ => panic!("{case}: missing view"),
                }
            }
        }
    }

    #[test]
    fn whole_file_remaps_a_reused_level_in_both_range_and_override() {
        let mut other = Session::new();
        let id = run(&mut other, "level", json!({"name": "Mezzanine", "elevation": 1500}))["id"].as_u64().unwrap();
        run(&mut other, "modify", json!({"id": id, "view_range": {"depth_from": {"level": FIRST_ID}}}));
        run(&mut other, "graphics", json!({"view": id, "elements": {FIRST_ID.to_string(): {"halftone": true}}}));
        let mut s = Session::new();
        insert_file(&mut s, &mut other).unwrap();
        let level = s.model.level(other.model.guid(id)).unwrap();
        let here = s.model.guid(FIRST_ID);
        assert_eq!(level.view_range.depth_from, Base::Level(here));
        assert!(level.graphics.elements[&here].halftone);
    }

    #[test]
    fn whole_file_keeps_levels_at_a_different_elevation() {
        for elevation in [0.5, 2000.0] {
            let mut other = Session::new();
            run(&mut other, "level", json!({"name": "Mezzanine", "elevation": 1500}));
            let wall = run(&mut other, "wall", json!({"points": [[0, 0], [4000, 0]], "top_level": "Mezzanine"}));
            let wall = other.model.guid(wall["ids"][0].as_u64().unwrap());
            let mut s = Session::new();
            run(&mut s, "modify", json!({"id": FIRST_ID, "elevation": elevation}));
            insert_file(&mut s, &mut other).unwrap();
            let wall = s.model.wall(wall).unwrap();
            assert_eq!(s.model.level(wall.level).unwrap().elevation, 0.0);
            assert_eq!(s.model.level(wall.top_level.unwrap()).unwrap().elevation, 1500.0);
            assert_eq!(s.model.level(FIRST_ID).unwrap().elevation, elevation);
        }
    }

    #[test]
    fn a_camera_view_comes_in_with_its_camera_and_its_own_name() {
        let mut other = Session::new();
        run(&mut other, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        let made = run(&mut other, "camera", json!({"eye": [-5000.0, -4000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0], "lens": 24}));
        let camera_there = made["id"].as_u64().unwrap();
        let path = std::env::temp_dir().join(format!("bimcraft-insert-camera-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut other, "save", json!({"path": path}));
        // This project already has a Camera 1, so the inserted one is named apart.
        let mut s = Session::new();
        run(&mut s, "camera", json!({"eye": [0.0, -9000.0, 1700.0], "target": [4000.0, 3000.0, 1000.0]}));
        let r = run(&mut s, "insert", json!({"path": path, "ids": [camera_there]}));
        let _ = std::fs::remove_file(&path);
        let here = r["ids"][camera_there.to_string()].as_u64().unwrap();
        let Some(Element::View3D(v)) = s.model.elements.get(here) else { panic!("the camera view came in") };
        assert_eq!(v.camera, Some(crate::model::ViewCamera { eye: [-5000.0, -4000.0, 1600.0], target: [4000.0, 3000.0, 1200.0] }));
        assert_eq!(v.perspective.filter(|p| p.on).map(|p| p.lens), Some(24.0));
        assert_eq!(v.name, "Camera 2", "named apart from this project's");
        assert_eq!(s.model.check(), Ok(()));
    }

    /// Two projects with a duplicated plan, an area plan, a numbered section and a callout each, named and numbered alike.
    #[test]
    fn plans_and_numbered_sections_and_callouts_of_a_name_both_have_come_in_beside_the_others() {
        let mut other = Session::new();
        let (level, wall) = (FIRST_ID, run(&mut other, "wall", json!({"points": [[0, 0], [9000, 0]]}))["ids"][0].clone());
        let fill = |s: &mut Session| {
            run(s, "duplicate_view", json!({"view": level, "name": "Furniture"}));
            run(s, "area_plan", json!({"level": level}));
            run(s, "section", json!({"start": [2000, -2000], "end": [2000, 2000], "number": "1"}));
            run(s, "detail_view", json!({"parent": level, "region": [[0, 0], [500, 500]], "name": "Corner"}));
        };
        fill(&mut other);
        let path = std::env::temp_dir().join(format!("bimcraft-insert-views-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut other, "save", json!({"path": path}));
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [9000, 0]]}));
        fill(&mut s);
        let names = |s: &Session| {
            let mut all: Vec<String> = Vec::new();
            for e in s.model.elements.values() {
                match e {
                    Element::PlanView(v) => all.push(v.name.clone()),
                    Element::Section(v) => all.push(format!("section {}", v.number.clone().unwrap_or_default())),
                    Element::DetailView(v) => all.push(format!("{} / {}", v.number, v.name)),
                    _ => {}
                }
            }
            all.sort();
            all
        };
        let mine = ["D-01 / D-01 Corner", "Furniture", "Level 1 Area Plan", "section 1"];
        assert_eq!(names(&s), mine);
        run(&mut s, "insert", json!({"path": path}));
        let both = [
            "D-01 / D-01 Corner",
            "D-02 / D-02 Corner",
            "Furniture",
            "Furniture 2",
            "Level 1 Area Plan",
            "Level 1 Area Plan 2",
            "section 1",
            "section 2",
        ];
        assert_eq!(names(&s), both);
        assert_eq!(s.model.check(), Ok(()));
        // And one plan by its id, onto this project's level.
        let plan = other.model.elements.iter().find(|(_, e)| matches!(e, Element::PlanView(v) if v.name == "Furniture")).map(|(id, _)| *id);
        run(&mut s, "insert", json!({"path": path, "ids": [plan, wall]}));
        let _ = std::fs::remove_file(&path);
        assert!(names(&s).contains(&"Furniture 3".to_string()), "{:?}", names(&s));
        assert_eq!(s.model.check(), Ok(()));
    }

    #[test]
    fn a_model_group_comes_in_with_its_type_apart_from_another_of_its_name_here() {
        let group = |s: &mut Session, points: Value| {
            let walls = run(s, "wall", json!({"points": points}))["ids"].clone();
            run(s, "create_group", json!({"ids": walls}))["id"].as_u64().unwrap()
        };
        let mut other = Session::new();
        let there = group(&mut other, json!([[0, 0], [4000, 0], [4000, 3000]]));
        let path = std::env::temp_dir().join(format!("bimcraft-insert-group-{}.bimcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        run(&mut other, "save", json!({"path": path}));
        // This project has a Model Group 1 of its own, of one wall: the other's comes in as Model Group 1 2, its walls with it.
        let mut s = Session::new();
        group(&mut s, json!([[0, -9000], [2000, -9000]]));
        let r = run(&mut s, "insert", json!({"path": path, "ids": [there]}));
        let _ = std::fs::remove_file(&path);
        let here = r["ids"][there.to_string()].as_u64().unwrap();
        let Some(Element::ModelGroup(g)) = s.model.elements.get(here) else { panic!("the group came in: {r}") };
        assert_eq!(g.type_name, "Model Group 1 2");
        assert_eq!(s.model.model_groups["Model Group 1 2"].members.len(), 2);
        assert_eq!(s.model.model_groups["Model Group 1"].members.len(), 1, "this project's own stays as it was");
        assert_eq!(crate::groups::members(&s.model, here).len(), 2);
        assert_eq!(crate::groups::conflicts(&s.model, here), Vec::<String>::new());
        assert_eq!(s.model.check(), Ok(()));
    }

    /// A reference plane's name is one plane's: one of a name taken here comes in as `name 2`, as a grid does, and what is
    /// hosted on it follows it.
    #[test]
    fn reference_planes_come_in_under_names_of_their_own() {
        let mut a = Session::new();
        run(&mut a, "reference_plane", json!({"name": "RP", "start": [0, 0], "end": [1000, 0]}));
        run(&mut a, "reference_plane", json!({"start": [0, 900], "end": [1000, 900]}));
        let path = std::env::temp_dir().join(format!("bimcraft-insert-planes-{}.bimc", std::process::id()));
        run(&mut a, "save", json!({"path": path}));
        let mut s = Session::new();
        run(&mut s, "reference_plane", json!({"name": "RP", "start": [0, 500], "end": [1000, 500]}));
        run(&mut s, "insert", json!({"path": path}));
        run(&mut s, "insert", json!({"path": path}));
        let _ = std::fs::remove_file(&path);
        let mut names: Vec<&str> =
            s.model.elements.values().filter_map(|e| if let Element::RefPlane(p) = e { Some(p.name.as_str()) } else { None }).collect();
        names.sort_unstable();
        assert_eq!(names, ["", "", "RP", "RP 2", "RP 3"], "an unnamed one stays so");
        assert_eq!(s.model.check(), Ok(()));
    }
}

#[cfg(test)]
mod makemut_tests;
