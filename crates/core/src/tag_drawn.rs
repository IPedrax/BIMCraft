//! Views that tag as you draw: a plan names kinds (`Graphics::tag_new`, or its template's), and what is drawn of them in it has a tag, one
//! of the kind's default type at the first clear spot (`tag_spots.rs`).
//!
//! These are changes the engine answers, not a state it keeps true: an element made, a kind ticked, a view made. So a tag someone deletes
//! stays deleted, and what comes into sight some other way (a crop made larger) is for Tag All.
//!
//! A tag the view placed is marked so (`Tag::by_view`) until someone changes it. Unticking the kind, or a template that doesn't tick it, takes
//! those away and no others: one nobody touched is just what ticking the kind again would place, so nothing is lost by it.

use crate::engine::Session;
use crate::graphics::{Graphics, Group};
use crate::ids::{Changed, Guid, Id};
use crate::model::{Element, Model, PlanView, Tag};
use crate::tag_types;
use std::collections::{BTreeMap, BTreeSet};

/// The kinds a plan tags, each with the type its tags take; none, the kind's default.
pub type Ticks = BTreeMap<String, Option<String>>;

/// Commands that make elements nobody drew.
const NOT_DRAWING: &[&str] = &["insert", "import_osm", "import_mesh", "import_assets"];

/// Whether `ticks` name kinds that are tagged, and types that are for them.
pub(crate) fn check(m: &Model, ticks: &Ticks) -> Result<(), String> {
    for (kind, name) in ticks {
        if !tag_types::is_kind(kind) {
            return Err(format!("`tag_new`: `{kind}` is no kind that is tagged ({})", tag_types::kinds().join(", ")));
        }
        let Some(name) = name else { continue };
        let t = m.tag_types.get(name).ok_or_else(|| format!("`tag_new`: there's no tag type `{name}` for {kind}"))?;
        if t.of != *kind && t.of != tag_types::category_of(kind) {
            return Err(format!("`tag_new`: tag type `{name}` is for {}, not {kind}", t.of));
        }
    }
    Ok(())
}

/// The views and templates that named tag type `name`, which is going or is for another kind now, take the kind's default.
pub(crate) fn forget_type(m: &mut Model, name: &str) {
    let named = |g: &Graphics| g.tag_new.values().flatten().any(|n| n == name);
    let forget = |g: &mut Graphics| {
        for n in g.tag_new.values_mut().filter(|n| n.as_deref() == Some(name)) {
            *n = None;
        }
    };
    let views: Vec<Id> =
        (m.elements.iter()).filter(|(_, e)| crate::graphics::graphics_of_element(e).is_some_and(named)).map(|(id, _)| *id).collect();
    for id in views {
        if let Some(g) = m.elements.get_mut(id).and_then(crate::graphics::graphics_mut) {
            forget(g);
        }
    }
    let templates: Vec<String> = m.view_templates.iter().filter(|(_, t)| named(&t.graphics)).map(|(n, _)| n.clone()).collect();
    for n in templates {
        if let Some(t) = m.view_templates.get_mut(&n) {
            forget(&mut t.graphics);
        }
    }
}

/// The kinds `g` ticks: its own, or the template's it follows where that says.
fn ticks<'a>(m: &'a Model, g: &'a Graphics) -> &'a Ticks {
    let template = g.template.as_ref().and_then(|n| m.view_templates.get(n)).filter(|t| t.controls.contains(&Group::Tags));
    template.map_or(&g.tag_new, |t| &t.graphics.tag_new)
}

/// The kinds plan `view` tags as they are drawn.
pub fn ticks_of(m: &Model, view: impl crate::ids::Key) -> Option<&Ticks> {
    crate::graphics::graphics_of(m, view).map(|g| ticks(m, g))
}

/// The entry of `ticks` that element `id` comes under.
fn entry<'a>(m: &Model, ticks: &'a Ticks, id: Id) -> Option<(&'a String, &'a Option<String>)> {
    if ticks.is_empty() { None } else { m.tag_kinds(id).iter().find_map(|k| ticks.get_key_value(k)) }
}

/// A plan with tags of its own: a level's floor plan or its ceiling plan, or a plan view that depends on none.
#[derive(Clone, Copy)]
struct Plan {
    /// What holds its settings: the level, its plan made an element by a rename, or the plan view.
    key: Id,
    level: Guid,
    /// The plan view its tags name.
    view: Option<Guid>,
    ceiling: bool,
}

/// The plans of `m` that tag something, and what each does: by [`Plan::at`] and whether it is a ceiling plan.
fn plans(m: &Model) -> BTreeMap<(Guid, bool), (Plan, &Ticks)> {
    let lookup = m.lookup();
    let mut plans: Vec<Plan> = Vec::new();
    let mut own: BTreeMap<(Guid, bool), Id> = BTreeMap::new();
    for id in lookup.rare("planview") {
        match m.elements.get(id) {
            Some(Element::PlanView(v)) if v.primary => {
                own.insert((v.level, v.ceiling), id);
            }
            Some(Element::PlanView(v @ PlanView { parent: None, .. })) => {
                plans.push(Plan { key: id, level: v.level, view: m.elements.guid(id), ceiling: false });
            }
            _ => {}
        }
    }
    for (id, level) in lookup.levels().filter_map(|id| Some((id, m.elements.guid(id)?))) {
        for ceiling in [false, true] {
            plans.push(Plan { key: own.get(&(level, ceiling)).copied().unwrap_or(id), level, view: None, ceiling });
        }
    }
    plans.into_iter().filter_map(|p| Some(((p.at(), p.ceiling), (p, ticks_of(m, p.key).filter(|t| !t.is_empty())?)))).collect()
}

impl Plan {
    /// The plan that `view` is, a level (its floor plan), its own plan made an element, or a plan view: a dependent view's are its parent's
    /// tags. `ceiling`: a level's ceiling plan.
    fn of(m: &Model, view: Id, ceiling: bool) -> Option<Plan> {
        match m.elements.get(view)? {
            Element::Level(_) => Some(Plan { key: view, level: m.elements.guid(view)?, view: None, ceiling }),
            Element::PlanView(v) if v.primary => Some(Plan { key: view, level: v.level, view: None, ceiling: v.ceiling }),
            Element::PlanView(v) => {
                Some(Plan { key: view, level: v.level, view: v.parent.or_else(|| m.elements.guid(view)), ceiling: false })
            }
            _ => None,
        }
    }

    /// What it ticks: by its own settings, a dependent view's its parent's, a level's by its plan made an element, if it is one.
    fn ticks<'a>(&self, m: &'a Model) -> Option<&'a Ticks> {
        let own = |id: &Id| {
            let plan = m.elements.get(*id);
            matches!(plan, Some(Element::PlanView(v)) if v.primary && v.level == self.level && v.ceiling == self.ceiling)
        };
        let key = match self.view {
            Some(v) => m.elements.id(v)?,
            None => m.lookup().rare("planview").find(own).unwrap_or(self.key),
        };
        ticks_of(m, key).filter(|t| !t.is_empty())
    }

    /// What it shows of the kinds it ticks.
    fn asked(&self, m: &Model) -> BTreeSet<Id> {
        let Some(ticks) = self.ticks(m) else { return BTreeSet::new() };
        let ids: BTreeSet<Id> = (m.elements.iter())
            .filter(|(id, e)| m.level_of(e) == Some(self.level) && entry(m, ticks, **id).is_some())
            .map(|(id, _)| *id)
            .collect();
        self.shows(m, &ids)
    }

    /// Its key as the tags in it name it.
    fn at(&self) -> Guid {
        self.view.unwrap_or(self.level)
    }

    /// Those of `ids`, elements of its level, that it shows. A ceiling plan's are its ceilings, and the components its floor plan doesn't
    /// show, so that nothing is tagged in both.
    fn shows(&self, m: &Model, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
        if !self.ceiling {
            return crate::render::shown_among(m, self.key, ids.iter().copied());
        }
        let below = crate::render::shown_among(m, self.level, ids.iter().copied());
        let look = crate::graphics::Look::of(m, self.key);
        let kept = |id: &Id| match m.elements.get(*id) {
            Some(Element::Ceiling(_)) => true,
            Some(Element::Component(_)) => !below.contains(id),
            _ => false,
        };
        ids.iter().copied().filter(|id| kept(id) && look.shows(*id)).collect()
    }

    /// Whether anything tags element `id` in it.
    fn tags(&self, m: &Model, id: Id) -> bool {
        let Some(g) = m.elements.guid(id) else { return false };
        // One that names the level's own plan, its element come to the level since, is in it too.
        let here = |t: &Tag| t.view == self.view || (self.view.is_none() && t.view == Some(self.level));
        let is = |t: &Tag| !m.tags_note(t) && here(t) && t.ceiling == self.ceiling;
        let lookup = m.lookup();
        let on = |g: Guid, of: &dyn Fn(&Tag) -> bool| {
            lookup.referrers(&g).any(|t| matches!(m.elements.get(t), Some(Element::Tag(t)) if t.host == g && is(t) && of(t)))
        };
        // Its own, or one of a window joined with it that names them all.
        let unit = || m.window_unit(id).map(|u| u.members).unwrap_or_default();
        on(g, &|_| true) || unit().into_iter().any(|o| o != id && on(m.guid(o), &|t| m.tagged_unit(t).is_some()))
    }

    /// Its tags: each with what it names, and whether the view placed it.
    fn all(&self, m: &Model) -> Vec<(Id, Id, bool)> {
        let lookup = m.lookup();
        let there: BTreeSet<Id> = match self.view {
            Some(v) => lookup.referrers(&v).collect(),
            None => crate::render::tags_of_level(m, &lookup, self.level),
        };
        (there.into_iter())
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::Tag(t)) if t.view == self.view && t.ceiling == self.ceiling => Some((id, m.elements.id(t.host)?, t.by_view)),
                _ => None,
            })
            .collect()
    }
}

/// What the views did after a command: the tags placed, by the plan they are in, and how many were taken away.
#[derive(Default)]
pub(crate) struct Did {
    placed: BTreeMap<Guid, Vec<Id>>,
    removed: usize,
    /// How many tags of the kinds no longer tagged stay, someone's own.
    stay: usize,
    /// Whether things came in from a file untagged, in a project with views that tag.
    came: bool,
}

/// Tags someone changed are theirs from now on, and so are copies of a view's tags but in a copy of the view. Before the engine itself
/// changes any (`tag_types::keep`, `tag_hosts::keep`): what it does to a tag leaves it the view's, as arranging one does.
pub(crate) fn touched(s: &mut Session, before: &Model, command: &str) {
    let m = &s.model;
    let Changed::Ids(changed) = m.elements.changed_since(&before.elements) else { return };
    let put = |t: &Tag| t.offset.filter(|_| !t.found);
    let same = |a: &Tag, b: &Tag| {
        (&a.type_name, &a.label, a.orientation, a.leader, a.leader_side) == (&b.type_name, &b.label, b.orientation, b.leader, b.leader_side)
            && (a.leader_bend, a.leader_end, put(a), a.host, a.own_words()) == (b.leader_bend, b.leader_end, put(b), b.host, b.own_words())
    };
    let theirs: Vec<Id> = (changed.into_iter())
        .filter(|id| match (before.elements.get(*id), m.elements.get(*id)) {
            (Some(Element::Tag(was)), Some(Element::Tag(t))) => t.by_view && !same(was, t),
            (None, Some(Element::Tag(t))) => t.by_view && command != "duplicate_view",
            _ => false,
        })
        .collect();
    if theirs.is_empty() {
        return;
    }
    let m = s.model_mut();
    for id in theirs {
        if let Some(Element::Tag(t)) = m.elements.get_mut(id) {
            t.by_view = false;
        }
    }
}

/// Tag what the command that turned `before` into the session's model made, in the plans that tag its kind; and where it changed what a
/// plan tags, take away the tags the plan placed of what it no longer does, and tag what it now does.
pub(crate) fn keep(s: &mut Session, before: &Model, command: &str) -> Did {
    let mut did = Did::default();
    let m = &s.model;
    let now = plans(m);
    let was = plans(before);
    if now.is_empty() && was.is_empty() {
        return did;
    }
    let mut gone: BTreeSet<Id> = BTreeSet::new();
    for (at, (plan, old)) in &was {
        let none = Ticks::new();
        let new = now.get(at).map_or(&none, |(_, ticks)| *ticks);
        if new == *old || !m.elements.contains_key(at.0) {
            continue;
        }
        for (tag, host, by_view) in plan.all(m) {
            if entry(m, old, host).is_some() && entry(m, new, host).is_none() {
                if by_view {
                    gone.insert(tag);
                } else {
                    did.stay += 1;
                }
            }
        }
    }
    let new = || -> BTreeSet<Id> {
        let new = |id: &Id| m.elements.guid(*id).is_some_and(|g| m.elements.contains_key(*id) && before.elements.id(g).is_none());
        match m.elements.changed_since(&before.elements) {
            Changed::Ids(ids) => ids.into_iter().filter(new).collect(),
            Changed::All => m.elements.keys().copied().filter(new).collect(),
        }
    };
    let made = if NOT_DRAWING.contains(&command) { BTreeSet::new() } else { new() };
    let came = if command == "insert" { new() } else { BTreeSet::new() };
    did.came = now.values().any(|(plan, ticks)| {
        let of_level = |id: &Id| m.elements.get(*id).and_then(|e| m.level_of(e)) == Some(plan.level);
        let asked: BTreeSet<Id> = came.iter().copied().filter(|id| entry(m, ticks, *id).is_some() && of_level(id)).collect();
        !asked.is_empty() && plan.shows(m, &asked).into_iter().any(|id| !plan.tags(m, id))
    });
    let mut tags: Vec<Tag> = Vec::new();
    for (at, (plan, ticks)) in &now {
        let old = was.get(at).map(|(_, ticks)| *ticks);
        let fresh = |id: Id| entry(m, ticks, id).is_some() && old.is_none_or(|old| entry(m, old, id).is_none());
        let of_level = |id: &Id| m.elements.get(*id).and_then(|e| m.level_of(e)) == Some(plan.level);
        let asked: BTreeSet<Id> = if old == Some(*ticks) {
            made.iter().copied().filter(|id| entry(m, ticks, *id).is_some() && of_level(id)).collect()
        } else {
            // The level first: asking each element of the project for its kinds takes far longer.
            (m.elements.keys().copied())
                .filter(|id| of_level(id) && (made.contains(id) && entry(m, ticks, *id).is_some() || fresh(*id)))
                .collect()
        };
        if asked.is_empty() {
            continue;
        }
        let named = |id: Id| entry(m, ticks, id).and_then(|(_, name)| name.clone()).or_else(|| m.default_tag_type(id).cloned());
        for id in crate::tag_types::one_a_unit(m, plan.shows(m, &asked).into_iter().collect(), named) {
            let Some(type_name) = named(id) else { continue };
            if plan.tags(m, id) {
                continue;
            }
            tags.push(Tag {
                host: m.guid(id),
                view: plan.view,
                ceiling: plan.ceiling,
                offset: None,
                found: false,
                by_view: true,
                orientation: m.new_tag_orientation(Some(&type_name), None),
                type_name: Some(type_name),
                leader: None,
                leader_bend: None,
                leader_end: None,
                leader_side: None,
                prefix: String::new(),
                suffix: String::new(),
                above: String::new(),
                below: String::new(),
                part: None,
                note: None,
                label: None,
                member: None,
                span: None,
                attach: crate::model::Attach::Middle,
            });
        }
    }
    if gone.is_empty() && tags.is_empty() {
        return did;
    }
    did.removed = gone.len();
    let m = s.model_mut();
    for id in gone {
        m.elements.remove(id);
    }
    let ids: Vec<Id> = tags.into_iter().map(|t| m.insert(Element::Tag(t))).collect();
    crate::tag_spots::arrange(m, &ids, false);
    for id in ids {
        if let Some(Element::Tag(t)) = m.elements.get(id)
            && let Some(plan) = t.view.or_else(|| m.elements.get(t.host).and_then(|e| m.level_of(e)))
        {
            did.placed.entry(plan).or_default().push(id);
        }
    }
    did
}

/// `v`, the reply of a command, saying what the views did: `tagged`, the tags placed in each plan; `untagged`, how many went, and
/// `kept_tags`, how many of their kinds are someone's own and stayed.
pub(crate) fn say(mut v: serde_json::Value, m: &Model, did: &Did) -> serde_json::Value {
    use serde_json::{Value, json};
    let Some(o) = v.as_object_mut() else { return v };
    if !did.placed.is_empty() {
        let each = did.placed.iter().map(|(plan, tags)| json!({"view": m.elements.id(*plan), "tags": tags})).collect();
        o.insert("tagged".into(), Value::Array(each));
    }
    if did.came {
        let more = json!(
            "some plans here tag what is drawn in them (`tag_new`); what came in from the file was not tagged: `tag` with `category` does"
        );
        match o.entry("warnings").or_insert_with(|| json!([])) {
            Value::Array(a) => a.push(more),
            other => *other = json!([other.clone(), more]),
        }
    }
    if did.removed > 0 {
        o.insert("untagged".into(), json!(did.removed));
        o.insert("kept_tags".into(), json!(did.stay));
    }
    v
}

/// What plan `view`, or its ceiling plan, shows of the kinds it tags and has no tag for: its tag deleted, or in sight since some other way.
pub fn missing(m: &Model, view: Id, ceiling: bool) -> Vec<Id> {
    let Some(plan) = Plan::of(m, view, ceiling) else { return Vec::new() };
    plan.asked(m).into_iter().filter(|id| !plan.tags(m, *id)).collect()
}

/// Of the kinds the plans among `views` tag, what they show that has a tag in none of them: near enough a sure miss in a set that is going
/// out, where an element left without one here may well have its tag in an enlarged plan. A sheet in `views` counts for the plans on it.
pub fn missing_from(m: &Model, views: &[Id]) -> Vec<Id> {
    let mut plans: BTreeMap<Id, Plan> = BTreeMap::new();
    let on = |id: Id| -> Vec<Id> {
        let Some(sheet) = m.sheet(id).and(m.elements.guid(id)) else { return vec![id] };
        let view = |v: Id| match m.elements.get(v) {
            Some(Element::Viewport(v)) => m.elements.id(v.view),
            _ => None,
        };
        m.lookup().referrers(&sheet).filter_map(view).collect()
    };
    for id in views.iter().flat_map(|id| on(*id)) {
        if let Some(plan) = Plan::of(m, id, false) {
            plans.insert(id, plan);
        }
    }
    let asked: BTreeSet<Id> = plans.values().flat_map(|p| p.asked(m)).collect();
    asked.into_iter().filter(|id| !plans.values().any(|p| p.tags(m, *id))).collect()
}

/// The plans other than `view` that have a tag of element `id`: a view, or a level for its own plans.
pub fn tagged_in(m: &Model, id: Id, view: Id) -> Vec<Id> {
    let Some(g) = m.elements.guid(id) else { return Vec::new() };
    let level = m.elements.get(id).and_then(|e| m.level_of(e));
    let plan = |t: Id| match m.elements.get(t) {
        Some(Element::Tag(t)) if t.host == g && !m.tags_note(t) => t.view.or(level).and_then(|v| m.elements.id(v)),
        _ => None,
    };
    let there: BTreeSet<Id> = m.lookup().referrers(&g).filter_map(plan).filter(|v| *v != view).collect();
    there.into_iter().collect()
}

/// The tag type that plan `view` names for tags of element `id`; none, the kind's default.
pub fn type_for(m: &Model, view: Id, ceiling: bool, id: Id) -> Option<String> {
    entry(m, Plan::of(m, view, ceiling)?.ticks(m)?, id)?.1.clone()
}

/// How many elements of each kind plan `view` would tag now if it were ticked, for the list of ticks: those without a tag there.
pub fn waiting(m: &Model, view: Id) -> BTreeMap<String, usize> {
    let mut n = BTreeMap::new();
    let Some(level) = m.plan_level(view).map(|l| m.guid(l)) else { return n };
    let of_level = |id: &Id| m.elements.get(*id).and_then(|e| m.level_of(e)) == Some(level);
    let ids: BTreeSet<Id> = m.elements.keys().copied().filter(|id| of_level(id) && m.default_tag_type(*id).is_some()).collect();
    for ceiling in [false, true] {
        let Some(plan) = Plan::of(m, view, ceiling).filter(|p| p.ceiling == ceiling) else { continue };
        for id in plan.shows(m, &ids).into_iter().filter(|id| !plan.tags(m, *id)) {
            for kind in m.tag_kinds(id) {
                *n.entry(kind).or_default() += 1;
            }
        }
    }
    n
}
