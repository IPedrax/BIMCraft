//! What a tag names when what it named goes: another element of its kind at the point it points to, there already or made
//! while the delete can still be undone.
//!
//! A tag goes with its host, as anything hosted does. The delete's undo step remembers it ([`Gone`]), so it is remembered just as
//! long as the delete is: no tag without a host is ever in the model or its file, and an undo brings back host and tag together.

use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::{Changed, Guid};
use crate::model::{Element, Id, Model, Tag};
use crate::rooms::Rooms;
use std::collections::{BTreeMap, BTreeSet};

/// How far past an element's outline a point still counts as on it, mm.
const REACH: f64 = 1.0;

/// A tag a command took away, as its undo step remembers it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gone {
    tag: Guid,
    /// What it was, when it went only because its host did; none for one deleted itself, which is not to come back.
    lost: Option<Lost>,
}

#[derive(Clone, Debug, PartialEq)]
struct Lost {
    was: Tag,
    /// Its host's category and level.
    category: &'static str,
    level: Guid,
    /// Where its leader ended and the point it named: it names what is at either, the first before the second.
    at: [P2; 2],
    /// Where its words stood.
    head: P2,
    /// The layer it named, of a material tag.
    layer: Option<crate::tag_parts::Placed>,
}

impl Lost {
    fn of(m: &Model, t: &Tag) -> Option<Lost> {
        // A note on a place names no element to lose, and a framing tag's member or field goes with its host.
        if t.note.is_some() || t.of_framing() {
            return None;
        }
        let host = m.elements.get(t.host)?;
        let (anchor, head) = m.tag_head(t)?;
        // In a section or an elevation, the place in plan of what it named, which another there now has.
        let (end, anchor) = match vertical(m, t) {
            true => (m.anchor(t.host)?, m.anchor(t.host)?),
            false => (m.tag_end(t, anchor), anchor),
        };
        Some(Lost {
            was: t.clone(),
            category: host.category(),
            level: m.level_of(host)?,
            at: [end, anchor],
            head,
            layer: m.placed_layer(t),
        })
    }

    /// The tag as it names `id`, where its words were: what its leader did belonged to what it named.
    fn on(&self, m: &Model, id: Id) -> Option<Tag> {
        let place = |p: P2| P2((p.0 * 1e3).round() / 1e3, (p.1 * 1e3).round() / 1e3);
        let mut tag = Tag { host: m.elements.guid(id)?, leader_bend: None, leader_end: None, ..self.was.clone() };
        let anchor = m.tag_anchor(&tag)?;
        tag.offset = tag.offset.map(|_| place(self.head - anchor));
        // A material's is on the same place of the new one, in the layer that is the same there.
        if let Some(layer) = &self.layer {
            tag.part = crate::tag_parts::layer_like(m, id, m.tag_view(&tag), layer).or(tag.part);
            tag.leader_end = self.was.leader_end.map(|_| place(self.at[0] - anchor)).filter(|_| !vertical(m, &tag));
        }
        Some(tag)
    }

    /// The one of `among` it now names: at its leader's end, else at the point it named.
    fn found(&self, m: &Model, among: &[Spot], free: impl Fn(Id) -> bool) -> Option<Id> {
        let like = |s: &&Spot| s.category == self.category && s.level == self.level;
        self.at.iter().find_map(|&p| {
            let there = among.iter().filter(like).filter(|s| s.may_hold(p)).map(|s| s.id);
            element_at(m, there.filter(|id| free(*id) && fits(m, &self.was, *id, self.level)), p)
        })
    }
}

/// Whether tag `t` is in a section, an elevation or a detail of one.
fn vertical(m: &Model, t: &Tag) -> bool {
    t.view.is_some_and(|v| m.vertical_view(v))
}

/// Whether tag `t` could name element `id`, one of its host's category: its type is of the element's kind, and the plan it is in,
/// of `level` unless it has its own, shows it.
fn fits(m: &Model, t: &Tag, id: Id, level: Guid) -> bool {
    let kind = t.type_name.as_ref().is_none_or(|name| m.tag_types.get(name).is_some_and(|of| m.tag_kinds(id).contains(&of.of)));
    kind && t.view.filter(|_| vertical(m, t)).is_none_or(|v| m.tag_seen_in(v, id))
        && m.elements
            .id(t.view.unwrap_or(level))
            .is_some_and(|plan| crate::areas::drawn_in(m, m.guid(plan), id) && crate::graphics::Look::of(m, plan).shows(id))
}

/// An element a tag might name, with the box in plan that holds it: worked out once, however many tags look for theirs.
struct Spot {
    id: Id,
    category: &'static str,
    level: Guid,
    /// None: only the element itself can say.
    within: Option<[P2; 2]>,
}

impl Spot {
    fn of(m: &Model, id: Id) -> Option<Spot> {
        let e = m.elements.get(id)?;
        let within = match e {
            Element::Door(o) | Element::Window(o) => {
                let wall = m.wall(o.host)?;
                let far = m.opening_dims(e).ok()?.width / 2.0 + m.thickness(wall) + 2.0 * REACH;
                let at = m.anchor(id)?;
                Some([at - P2(far, far), at + P2(far, far)])
            }
            Element::Wall(w) => {
                let far = m.thickness(w) + 2.0 * REACH;
                let [x0, y0, x1, y1] = crate::derived::axis_box(w);
                Some([P2(x0 - far, y0 - far), P2(x1 + far, y1 + far)])
            }
            Element::Component(_) => match crate::bounds::BoundsCache::new(0).get(m, id) {
                crate::bounds::Bounds::Box([lo, hi]) => Some([P2(lo[0] - REACH, lo[1] - REACH), P2(hi[0] + REACH, hi[1] + REACH)]),
                _ => None,
            },
            _ => None,
        };
        Some(Spot { id, category: e.category(), level: m.level_of(e)?, within })
    }

    fn may_hold(&self, p: P2) -> bool {
        self.within.is_none_or(|[lo, hi]| (lo.0..=hi.0).contains(&p.0) && (lo.1..=hi.1).contains(&p.1))
    }
}

impl Model {
    /// The element of its host's kind that tag `t` would name if its leader ended at `p`: none where
    /// there is none, or its own host is.
    pub fn tag_host_at(&self, t: &Tag, p: P2) -> Option<Id> {
        let own = self.elements.id(t.host).filter(|_| t.note.is_none())?;
        let host = self.elements.get(own)?;
        let level = self.level_of(host)?;
        // Its points are the drawing plane's there, not the plan's.
        if vertical(self, t) || t.of_framing() || self.tags_material(t) || on_element(self, own, p).is_some() {
            return None;
        }
        let like = |e: &Element| e.category() == host.category() && self.level_of(e) == Some(level);
        let there = self.elements.iter().filter(|(_, e)| like(e)).filter_map(|(id, _)| Spot::of(self, *id));
        element_at(self, there.filter(|s| s.may_hold(p) && fits(self, t, s.id, level)).map(|s| s.id), p)
    }

    /// The room whose floor is at `p` in plan `view` of `level`, for the Tag tool where nothing else is under the pointer: none where
    /// it has its tag, the view hides it or its crop leaves `p` out.
    pub fn room_to_tag(&self, view: Id, level: Id, p: P2) -> Option<Id> {
        let turned = crate::scope_box::crop_turn(self, view).is_some_and(|t| t != 0.0);
        if let Some([lo, hi]) = self.shown_crop(view).filter(|_| !turned)
            && !((lo.0..=hi.0).contains(&p.0) && (lo.1..=hi.1).contains(&p.1))
        {
            return None;
        }
        let room = Rooms::new(self).room_at(self.guid(level), p)?;
        (crate::graphics::Look::of(self, view).shows(room) && !self.room_has_tag(room, view, level)).then_some(room)
    }

    /// Whether `id` is a room with a tag in plan `view` of `level`.
    pub fn room_has_tag(&self, id: Id, view: Id, level: Id) -> bool {
        matches!(self.elements.get(id), Some(Element::Room(_))) && tagged(self, id, (self.guid(view), false), self.guid(level))
    }
}

/// How far from the point element `id` names `p` is, when `p` is on the element in plan; none when it isn't.
pub(crate) fn on_element(m: &Model, id: Id, p: P2) -> Option<f64> {
    let e = m.elements.get(id)?;
    let anchor = m.anchor(id)?;
    let on = match e {
        Element::Door(o) | Element::Window(o) => {
            let wall = m.wall(o.host)?;
            let (along, off) = crate::walls::Axis::of(wall).project(p);
            let half = m.opening_dims(e).ok()?.width / 2.0;
            // From the wall's line, as its faces may lie either side of it: its whole thickness.
            (along - o.offset).abs() <= half + REACH && off.abs() <= m.thickness(wall) + REACH
        }
        Element::Wall(w) => crate::walls::Axis::of(w).distance(p, 0.0) <= m.thickness(w) + REACH,
        Element::Room(r) => Rooms::new(m)
            .region(r)
            .map_or(p.dist(r.point) <= REACH, |g| geom::contains(&g.outer, p) && !g.holes.iter().any(|h| geom::contains(h, p))),
        Element::Area(a) => {
            let region = Rooms::new(m).areas().bound(id, a);
            region.map_or(p.dist(anchor) <= REACH, |g| crate::model::region_holds(&g, p))
        }
        Element::Floor(f) => geom::contains(&f.boundary, p),
        Element::Ceiling(c) => geom::contains(&c.boundary, p),
        Element::Roof(r) => geom::contains(&r.boundary, p),
        Element::Toposolid(t) => geom::contains(&t.boundary, p),
        Element::Mass(ms) => geom::contains(&ms.boundary, p),
        Element::FramingMember(mb) => {
            // The projected solid, including upright, sloping and multi-ply members.
            let hull = mb.footprint();
            geom::contains(&hull, p) || hull.iter().zip(hull.iter().cycle().skip(1)).any(|(&a, &b)| geom::dist_to_segment(p, a, b) <= REACH)
        }
        Element::Railing(_) | Element::Rebar(_) => {
            let line = m.plan_line(e);
            p.dist(anchor) <= REACH || line.windows(2).any(|w| geom::dist_to_segment(p, w[0], w[1]) <= REACH)
        }
        e => match (e.run(), crate::bounds::BoundsCache::new(0).get(m, id)) {
            (Some(r), _) if r.curve.bow.is_some() => {
                let reach = m.run_geom(e).map_or(0.0, |g| g.width / 2.0) + REACH;
                m.member_line(e).windows(2).any(|w| geom::dist_to_segment(p, w[0], w[1]) <= reach)
            }
            (Some(r), _) => geom::dist_to_segment(p, r.start, r.end) <= m.run_geom(e).map_or(0.0, |g| g.width / 2.0) + REACH,
            (None, crate::bounds::Bounds::Box([lo, hi])) => (0..2).all(|k| {
                let x = if k == 0 { p.0 } else { p.1 };
                lo[k] - REACH <= x && x <= hi[k] + REACH
            }),
            _ => p.dist(anchor) <= REACH,
        },
    };
    on.then(|| p.dist(anchor))
}

/// Of `among`, the element that point `p` is on, the one whose own point is nearest it, then the lowest id.
pub(crate) fn element_at(m: &Model, among: impl IntoIterator<Item = Id>, p: P2) -> Option<Id> {
    (among.into_iter())
        .filter_map(|id| on_element(m, id, p).map(|far| (far, id)))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, id)| id)
}

/// The plan a tag is in, a level's own or a view, and whether its ceiling plan.
fn plan_of(t: &Tag, level: Guid) -> (Guid, bool) {
    (t.view.unwrap_or(level), t.ceiling)
}

/// Whether anything tags element `id` in `plan`.
fn tagged(m: &Model, id: Id, plan: (Guid, bool), level: Guid) -> bool {
    let Some(g) = m.elements.guid(id) else { return false };
    m.lookup()
        .referrers(&g)
        .any(|t| matches!(m.elements.get(t), Some(Element::Tag(t)) if t.host == g && !m.tags_note(t) && plan_of(t, level) == plan))
}

/// Give the tags that lost what they named, to the command that turned `before` into the session's model or to one that can still
/// be undone, what is now of its kind at the point they point to. `named` are what the command was told to delete. The tags given
/// one and what each names; and the tags that went, for the command's undo step.
pub(crate) fn keep(s: &mut Session, before: &Model, named: &BTreeSet<Id>) -> (Vec<(Id, Id)>, Vec<Gone>) {
    let m = &s.model;
    let changed = match m.changed_since(before) {
        Changed::Ids(ids) => ids,
        Changed::All => before.elements.keys().chain(m.elements.keys()).copied().collect(),
    };
    let mut gone: Vec<Gone> = (changed.iter())
        .filter(|id| !m.elements.contains_key(id))
        .filter_map(|id| match before.elements.get(*id) {
            Some(Element::Tag(t)) => {
                let alone = named.contains(id) || m.elements.id(t.host).is_some();
                let lost = if alone { None } else { Lost::of(before, t) };
                Some(Gone { tag: before.elements.guid(*id)?, lost })
            }
            _ => None,
        })
        .collect();
    let made: Vec<Id> = changed.iter().copied().filter(|id| !before.elements.contains_key(id) && m.elements.contains_key(id)).collect();
    if gone.is_empty() && (made.is_empty() || s.tags_gone().next().is_none()) {
        return (Vec::new(), gone);
    }
    // Two tags of one element may both go to one; a tag of another's, or one that is there already, keeps the rest out.
    let mut taken: BTreeMap<(Id, (Guid, bool)), Guid> = BTreeMap::new();
    let mut back: Vec<(Guid, Id, Tag)> = Vec::new();
    let mut give = |tag: Guid, lost: &Lost, among: &[Spot]| {
        let plan = plan_of(&lost.was, lost.level);
        let free = |id: Id| match taken.get(&(id, plan)) {
            Some(host) => *host == lost.was.host,
            // Any number of material tags may be on one.
            None => m.tags_note(&lost.was) || !tagged(m, id, plan, lost.level),
        };
        let Some((id, t)) = lost.found(m, among, free).and_then(|id| Some((id, lost.on(m, id)?))) else { return false };
        taken.insert((id, plan), lost.was.host);
        back.push((tag, id, t));
        true
    };
    // What the command took: another there already, or made by the command itself.
    let kinds: BTreeSet<&str> = gone.iter().filter_map(|g| Some(g.lost.as_ref()?.category)).collect();
    if !kinds.is_empty() {
        let there: Vec<Spot> =
            m.elements.iter().filter(|(_, e)| kinds.contains(e.category())).filter_map(|(id, _)| Spot::of(m, *id)).collect();
        gone.retain(|g| !g.lost.as_ref().is_some_and(|lost| give(g.tag, lost, &there)));
    }
    // What a command before it took, the latest first: what this one made.
    if !made.is_empty() {
        let mut seen: BTreeSet<Guid> = gone.iter().map(|g| g.tag).collect();
        let made: Vec<Spot> = made.iter().filter_map(|id| Spot::of(m, *id)).collect();
        for g in s.tags_gone() {
            if seen.insert(g.tag)
                && m.elements.id(g.tag).is_none()
                && let Some(lost) = &g.lost
            {
                give(g.tag, lost, &made);
            }
        }
    }
    if back.is_empty() {
        return (Vec::new(), gone);
    }
    let m = s.model_mut();
    let mut given = Vec::new();
    for (guid, host, t) in back {
        let id = m.fresh_id();
        if m.elements.insert_as(id, guid, Element::Tag(t)).is_ok() {
            given.push((id, host));
        }
    }
    (given, gone)
}

/// Tag `t`, copied from model `from` without what it names, as it names the one of its kind at the place it comes to in `to`, moved
/// `by` in plan; `now` is as the view it is pasted into has it, of `level`. Or why it can't be pasted.
pub(crate) fn pasted(to: &Model, from: &Model, t: &Tag, now: &Tag, level: Guid, by: P2) -> Result<Tag, String> {
    const NOTHING: &str = "nothing of its kind is there to name; copy what it names too";
    if vertical(from, t) || vertical(to, now) {
        return Err(NOTHING.into());
    }
    let mut lost = Lost::of(from, t).ok_or(NOTHING)?;
    // A type this project lacks comes with the tag.
    let type_name = now.type_name.clone().filter(|name| to.tag_types.contains_key(name));
    (lost.was, lost.level) = (Tag { type_name, ..now.clone() }, level);
    lost.at = lost.at.map(|p| p + by);
    lost.head = lost.head + by;
    let there: Vec<Spot> =
        to.elements.iter().filter(|(_, e)| e.category() == lost.category).filter_map(|(id, _)| Spot::of(to, *id)).collect();
    let plan = plan_of(now, level);
    match lost.found(to, &there, |id| !tagged(to, id, plan, level)) {
        Some(id) => Ok(Tag { type_name: now.type_name.clone(), ..lost.on(to, id).ok_or(NOTHING)? }),
        None if lost.found(to, &there, |_| true).is_some() => Err("what is there of its kind has a tag in this view already".into()),
        None => Err(NOTHING.into()),
    }
}

/// Of tags `ids`, copied to where `to` takes them while what each names stays: those that come to another of its kind, each as it names
/// that one.
pub(crate) fn landed(m: &Model, ids: impl IntoIterator<Item = Id>, to: &dyn Fn(P2) -> P2) -> BTreeMap<Id, Tag> {
    let copied: Vec<(Id, Lost)> = (ids.into_iter())
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Tag(t)) => Some((id, Lost::of(m, t)?)),
            _ => None,
        })
        .map(|(id, lost)| (id, Lost { at: lost.at.map(to), head: to(lost.head), ..lost }))
        .collect();
    let kinds: BTreeSet<&str> = copied.iter().map(|(_, lost)| lost.category).collect();
    let there: Vec<Spot> = if kinds.is_empty() {
        Vec::new()
    } else {
        m.elements.iter().filter(|(_, e)| kinds.contains(e.category())).filter_map(|(id, _)| Spot::of(m, *id)).collect()
    };
    (copied.into_iter())
        .filter_map(|(id, lost)| {
            let on = lost.found(m, &there, |_| true).filter(|on| m.elements.guid(*on) != Some(lost.was.host))?;
            Some((id, lost.on(m, on)?))
        })
        .collect()
}

/// The way the things of door, window or component `e` go in plan, along it and across it; none for anything else.
fn ways(m: &Model, e: &Element) -> Option<[P2; 2]> {
    let side = |flipped: bool| if flipped { -1.0 } else { 1.0 };
    match e {
        Element::Door(o) | Element::Window(o) => {
            let axis = crate::walls::Axis::of(m.wall(o.host)?);
            let along = axis.at(o.offset + 1.0, 0.0) - axis.at(o.offset - 1.0, 0.0);
            let along = along * (1.0 / along.length().max(1e-9));
            Some([along * side(o.flip_hand), along.perp() * side(o.flip_facing)])
        }
        Element::Component(c) => {
            let (sin, cos) = c.angle.to_radians().sin_cos();
            Some([P2(cos, sin) * side(c.mirrored), P2(-sin, cos)])
        }
        _ => None,
    }
}

/// The leaders that bend or end off a door, window or component the command turned or flipped where it stands go round with it:
/// they point at a part of it. One whose tag the command changed itself is as that left it, and one whose wall went round has its
/// opening where it was.
pub(crate) fn turn(s: &mut Session, before: &Model) {
    let m = &s.model;
    let Changed::Ids(ids) = m.changed_since(before) else { return };
    let near = |a: P2, b: P2| a.dist(b) < 1e-6;
    let micron = |p: P2| P2((p.0 * 1e3).round() / 1e3, (p.1 * 1e3).round() / 1e3);
    let mut turned: Vec<(Id, Option<P2>, Option<P2>)> = Vec::new();
    for &id in &ids {
        let (Some(old), Some(new)) = (before.elements.get(id), m.elements.get(id)) else { continue };
        let still = match (old, new) {
            (Element::Door(a), Element::Door(b)) | (Element::Window(a), Element::Window(b)) => {
                a.host == b.host && before.wall(a.host).map(|w| (w.start, w.end)) == m.wall(b.host).map(|w| (w.start, w.end))
            }
            (Element::Component(_), Element::Component(_)) => true,
            _ => false,
        };
        let (true, Some(a), Some(b), Some(g)) = (still, ways(before, old), ways(m, new), m.elements.guid(id)) else { continue };
        if near(a[0], b[0]) && near(a[1], b[1]) {
            continue;
        }
        for tag in m.lookup().referrers(&g) {
            if let (Some(Element::Tag(t)), Some(Element::Tag(was))) = (m.elements.get(tag), before.elements.get(tag))
                && t == was
                && !vertical(m, t)
                && (t.leader_bend.is_some() || t.leader_end.is_some())
            {
                let to = |p: P2| micron(b[0] * p.dot(a[0]) + b[1] * p.dot(a[1]));
                turned.push((tag, t.leader_bend.map(to), t.leader_end.map(to)));
            }
        }
    }
    if turned.is_empty() {
        return;
    }
    let m = s.model_mut();
    for (id, bend, end) in turned {
        if let Some(Element::Tag(t)) = m.elements.get_mut(id) {
            (t.leader_bend, t.leader_end) = (bend, end);
        }
    }
}

/// `v`, the reply of a command, naming the tags it gave something else to name and what: `retagged`.
pub(crate) fn say(mut v: serde_json::Value, given: &[(Id, Id)]) -> serde_json::Value {
    if let (false, Some(o)) = (given.is_empty(), v.as_object_mut()) {
        let each = given.iter().map(|(tag, element)| serde_json::json!({"tag": tag, "element": element})).collect();
        o.insert("retagged".into(), serde_json::Value::Array(each));
    }
    v
}
