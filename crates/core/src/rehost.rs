//! Pick New Host: eligibility for moving an existing ordinary opening to a different straight wall, and a work plane-based
//! component to another face, reference plane or level. An opening's placement and fit still use `modify` and the model's
//! checks; a component is placed as Edit Work Plane places it, and only on the face itself ([`placed`]). What a pick in a plan
//! or in the 3D view asks for is [`in_plan`] and [`in_space`], the command's own params.

use serde_json::{Value, json};

use crate::geom::P2;
use crate::model::{Component, Element, FaceRole, Guid, Id, Model, Opening, Wall};
use crate::view3d::{P3, Surface};
use crate::walls::{self, Axis};

fn wall(m: &Model, id: Id) -> Result<&Wall, String> {
    let w = m.wall(id).ok_or_else(|| format!("Pick New Host: {id} is not a wall"))?;
    if w.arc != 0.0 || w.panel_of.is_some() || crate::curtain::pattern(m, w).is_some() {
        return Err("Pick New Host supports ordinary straight walls, not curved walls or curtain panels".into());
    }
    if w.slant != 0.0 || !w.profile.is_empty() {
        return Err("Pick New Host does not support slanted or profiled walls; choose an ordinary upright wall".into());
    }
    if crate::groups::group_of(m, id).is_some() {
        return Err("Pick New Host does not support grouped walls; choose an ungrouped wall".into());
    }
    Ok(w)
}

/// The opening a front end may offer Pick New Host for. Edit Group is checked separately on the session.
pub fn opening(m: &Model, id: Id) -> Result<&Opening, String> {
    let Some(Element::Door(o) | Element::Window(o)) = m.elements.get(id) else {
        return Err("Pick New Host: select one ordinary door or window".into());
    };
    if m.is_pinned(id) {
        return Err(format!("Pick New Host: opening {id} is pinned; unpin it first"));
    }
    if crate::groups::group_of(m, id).is_some() {
        return Err("Pick New Host does not support grouped openings".into());
    }
    let host = m.elements.id(o.host).ok_or_else(|| "Pick New Host: the source wall is missing".to_string())?;
    wall(m, host)?;
    Ok(o)
}

/// Validate the two hosts before changing anything. Sill and flips stay relative to the host's base and faces.
pub(crate) fn target(m: &Model, id: Id, new_host: Id) -> Result<(), String> {
    let o = opening(m, id)?;
    if m.same(o.host, new_host) {
        return Err("Pick New Host: choose another wall; use Move to reposition on the current host".into());
    }
    let old = m.wall(o.host).ok_or_else(|| "Pick New Host: the source wall is missing".to_string())?;
    let new = wall(m, new_host)?;
    if old.level != new.level || (m.own_base(old) - m.own_base(new)).abs() > 1e-6 {
        return Err("Pick New Host currently requires walls on the same level and at the same base elevation".into());
    }
    Ok(())
}

/// The component a front end may offer Pick New Host for: a work plane-based family's, standing on a level, a reference plane
/// or a face. Edit Group is checked separately on the session.
pub fn component(m: &Model, id: Id) -> Result<&Component, String> {
    let c = match m.elements.get(id) {
        Some(Element::Component(c)) => c,
        Some(Element::Nested(n)) => {
            return Err(format!("Pick New Host: {id} is a shared nested instance, part of {}; pick a host for that", m.shown(n.host)));
        }
        _ => return Err("Pick New Host: select one component of a work plane-based family".into()),
    };
    if m.placed_by_points(c) {
        return Err(format!("Pick New Host: component {id} is adaptive, and stands where its points put it"));
    }
    if !m.families.get(&c.family).is_some_and(|f| f.work_plane_based) {
        return Err(format!(
            "Pick New Host: family `{}` isn't work plane-based, so component {id} stands on its level alone; turn its \
             `work_plane_based` option on first",
            c.family
        ));
    }
    if m.is_pinned(id) {
        return Err(format!("Pick New Host: component {id} is pinned; unpin it first"));
    }
    if crate::groups::group_of(m, id).is_some() {
        return Err("Pick New Host does not support grouped components".into());
    }
    Ok(c)
}

/// Whether Pick New Host puts a component on element `host`, whose face or plane is asked for: not in a group, and no slanted
/// wall, whose hosted components stand as on an upright one (`Model::face_at`), off the face drawn.
pub(crate) fn component_target(m: &Model, host: Guid) -> Result<(), String> {
    if m.wall(host).is_some_and(|w| w.slant != 0.0) {
        return Err("Pick New Host does not support slanted walls; choose an upright wall".into());
    }
    if m.elements.id(host).is_some_and(|id| crate::groups::group_of(m, id).is_some()) {
        return Err("Pick New Host does not support grouped hosts; choose an ungrouped element".into());
    }
    Ok(())
}

/// The component `pick_new_host` would leave for `params` (`{id, host, at?}`), and its id; or why it is refused. The command
/// and a front end's preview are both this, so what is shown is what a click makes; the model's own check comes after.
pub fn placed(m: &Model, params: &Value) -> Result<(Id, Component), String> {
    crate::commands::pick_component(m, params)
}

/// A point to a micron, as commands are given one.
fn micron(v: f64) -> f64 {
    (v * 1e3).round() / 1e3 + 0.0
}

/// What a click at plan point `q` of `level`'s plan (a ceiling plan with `ceiling`) asks of [`placed`] for component `id`:
/// `over`, the wall or the upright reference plane under the pointer, at the height the component has now, a wall on the side
/// nearer the pointer; else the face Place on Face takes there (`Model::face_in_plan`). None where there is nothing to stand on.
pub fn in_plan(m: &Model, id: Id, level: Id, q: P2, ceiling: bool, over: Option<Id>) -> Option<Value> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return None };
    let z = m.elevation(c.level) + c.offset;
    let space = [q.0, q.1, z].map(micron);
    match over.and_then(|o| Some((o, m.elements.get(o)?))) {
        Some((o, Element::Wall(w))) => {
            let face = if Axis::of(w).project(q).1 >= walls::centre(m, w) { FaceRole::Exterior } else { FaceRole::Interior };
            Some(json!({"id": m.guid(id), "host": {"face": {"element": m.guid(o), "face": face}}, "at": space}))
        }
        Some((o, Element::RefPlane(p))) if p.upright() => Some(json!({"id": m.guid(id), "host": {"plane": m.guid(o)}, "at": space})),
        _ => {
            let (o, face) = m.face_in_plan(level, q, ceiling)?;
            Some(json!({"id": m.guid(id), "host": {"face": {"element": m.guid(o), "face": face}}, "at": [space[0], space[1]]}))
        }
    }
}

/// What a click on `under` in the 3D view asks of [`placed`] for component `id`: the face it is of there (`Model::face_role`),
/// or the level whose plane it is. None on anything else (an edge, another element, a linked model).
pub fn in_space(m: &Model, id: Id, under: Surface) -> Option<Value> {
    let at = under.at.map(micron);
    if m.level(under.id).is_some() {
        return Some(json!({"id": m.guid(id), "host": {"level": m.guid(under.id)}, "at": [at[0], at[1]]}));
    }
    let face = m.face_role(under.id, under.at, under.normal)?;
    Some(json!({"id": m.guid(id), "host": {"face": {"element": m.guid(under.id), "face": face}}, "at": at}))
}

/// The component and its shared nested instances, elements of their own: what a pick of its new host looks through.
pub fn own(m: &Model, id: Id) -> Vec<Id> {
    let nested = m.elements.guid(id).map(|g| m.nested_in(g)).unwrap_or_default();
    std::iter::once(id).chain(nested.into_iter().map(|(n, _)| n)).collect()
}

/// The eight corners of the box component `c` fills, turned and tilted as it stands: the near side's four round (low y in its
/// family's axes), then the far side's. None for one that builds nothing.
pub fn corners(m: &Model, c: &Component) -> Option<[P3; 8]> {
    let placed = m.component_placement(c);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in m.component_pieces(c).iter().flat_map(|p| p.tris.iter().flatten()).map(|q| placed.local(*q)) {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k]));
        }
    }
    if !lo.iter().chain(&hi).all(|v| v.is_finite()) {
        return None;
    }
    let at = |x: f64, y: f64, z: f64| placed.place([x, y, z]);
    Some([
        at(lo[0], lo[1], lo[2]),
        at(hi[0], lo[1], lo[2]),
        at(hi[0], lo[1], hi[2]),
        at(lo[0], lo[1], hi[2]),
        at(lo[0], hi[1], lo[2]),
        at(hi[0], hi[1], lo[2]),
        at(hi[0], hi[1], hi[2]),
        at(lo[0], hi[1], hi[2]),
    ])
}
