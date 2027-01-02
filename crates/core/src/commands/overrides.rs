//! Element graphic overrides given on: one element's to others (`match_overrides`), and a view's to other views
//! (`copy_view_overrides`). An override says how a view draws an element;
//! whether the view hides the element is its own, and no command here carries it
//! ([views and graphics](../../../../docs/areas/views-and-graphics.md#copying-graphic-overrides)).

use super::*;

/// The most views one `copy_view_overrides` writes to.
const MAX_TARGETS: usize = 1000;

/// Override `o` as element `id` takes it in place of `was`: whether it is hidden stays its own, and what is only a grid's (the
/// ends with a head) or a scan's (what colours its points) goes to another of those alone.
pub(crate) fn taken(m: &Model, o: &Override, id: Guid, was: Option<&Override>) -> Override {
    let was = was.cloned().unwrap_or_default();
    let e = m.elements.get(id);
    Override {
        hidden: was.hidden,
        shown: was.shown,
        heads: if matches!(e, Some(Element::Grid(_))) { o.heads.or(was.heads) } else { None },
        scan: if matches!(e, Some(Element::PointCloud(_))) { o.scan.or(was.scan) } else { None },
        ..o.clone()
    }
}

/// View `key` of `p`, none for a default 3D view nothing has made, with its graphics.
fn view_and_graphics(c: &str, m: &Model, p: &Value, key: &str) -> Result<(Option<Id>, Graphics), String> {
    let view = match p.get(key) {
        Some(Value::String(n)) if n.eq_ignore_ascii_case("{3D}") || n.eq_ignore_ascii_case("3D") => m.default_3d(),
        Some(v) if !v.is_null() => Some(view_param(c, m, &json!({"view": v}), false)?),
        _ => Some(view_param(c, m, &json!({}), false)?),
    };
    let Some(v) = view else { return Ok((None, Graphics::default())) };
    let g = graphics::graphics_of(m, v)
        .cloned()
        .ok_or_else(|| bad(c, format!("{} isn't a plan, a section, an elevation or a 3D view", view_title(m, v))))?;
    Ok((Some(v), g))
}

/// Graphics `g` checked and put in `view`, which is made when it is the default 3D view and nothing has made it.
fn put(c: &str, s: &mut Session, view: Option<Id>, g: Graphics) -> Result<Id, String> {
    if let Some(v) = view {
        not_dependent(c, &s.model, v, "graphics")?;
    }
    g.check(&s.model).map_err(|e| bad(c, e))?;
    let v = match view {
        Some(v) => v,
        None => s.model_mut().insert(Element::View3D(View3D::default_view())),
    };
    set_graphics(s.model_mut(), v, g);
    Ok(v)
}

/// Elements `key` of `p` names, each one `view` draws; a group is its members.
fn elements(c: &str, m: &Model, p: &Value, key: &str, view: Option<Id>) -> Result<Vec<Guid>, String> {
    let Some(Value::Array(list)) = p.get(key).filter(|v| v.as_array().is_some_and(|a| !a.is_empty() && a.len() <= graphics::MAX_ENTRIES))
    else {
        return Err(bad(c, format!("`{key}` is a list of element ids")));
    };
    let mut out = Vec::with_capacity(list.len());
    for v in list {
        let id: Guid = serde_json::from_value(v.clone()).map_err(|_| bad(c, format!("`{key}`: {v} is not an element id or GUID")))?;
        match m.elements.get(id).and_then(crate::groups::instance).and(m.elements.id(id)) {
            Some(group) => out.extend(crate::groups::drawn_members(m, group).into_iter().map(|x| m.guid(x))),
            None => out.push(drawn_element(c, m, id, view)?),
        }
    }
    out.dedup();
    Ok(out)
}

/// Match Graphic Overrides (see the catalog entry).
pub(super) fn match_overrides(s: &mut Session, p: &Value) -> R {
    let c = "match_overrides";
    only(c, p, &["view", "from", "from_view", "override", "to"])?;
    let m = &s.model;
    let (view, was) = view_and_graphics(c, m, p, "view")?;
    let given = |k: &str| p.get(k).filter(|v| !v.is_null());
    let o: Override = match (given("from"), given("override")) {
        (Some(from), None) => {
            let (from_view, g) = if given("from_view").is_some() { view_and_graphics(c, m, p, "from_view")? } else { (view, was.clone()) };
            let id: Guid =
                serde_json::from_value(from.clone()).map_err(|_| bad(c, format!("`from`: {from} is not an element id or GUID")))?;
            let id = drawn_element(c, m, id, from_view)?;
            g.elements.get(&id).cloned().unwrap_or_default()
        }
        (None, Some(o)) => serde_json::from_value(o.clone()).map_err(|e| bad(c, format!("`override`: {e}")))?,
        _ => return Err(bad(c, "give `from`, the element whose override the others take, or `override`, one itself")),
    };
    let to = elements(c, m, p, "to", view)?;
    let mut g = was.clone();
    for id in &to {
        let new = taken(m, &o, *id, g.elements.get(id));
        if new.is_empty() {
            g.elements.remove(id)
        } else {
            g.elements.insert(*id, new)
        };
    }
    let changed = to.iter().filter(|id| g.elements.get(id) != was.elements.get(id)).count();
    let view = if g == was { view } else { Some(put(c, s, view, g)?) };
    Ok(json!({"view": view, "matched": to.len(), "changed": changed}))
}

/// Copy View Overrides (see the catalog entry): what view `from` says of single elements, said in views `to` as well.
pub(super) fn copy_view_overrides(s: &mut Session, p: &Value) -> R {
    let c = "copy_view_overrides";
    only(c, p, &["from", "to", "hidden"])?;
    let hidden = match p.get("hidden") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(v) => return Err(bad(c, format!("`hidden` is true or false, not {v}"))),
    };
    let Some(from) = p.get("from").filter(|v| !v.is_null()) else {
        return Err(bad(c, "give `from`, the view whose elements' overrides are copied"));
    };
    let m = &s.model;
    let (source, given) = view_and_graphics(c, m, &json!({"view": from}), "view")?;
    let to = match p.get("to") {
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= MAX_TARGETS => a,
        _ => return Err(bad(c, format!("`to` is a list of 1 to {MAX_TARGETS} views"))),
    };
    // Each view once, and never the source: a dependent view's graphics are its parent's, so that is the one it stands for.
    let origin = source.and_then(|v| m.elements.id(m.plan_source(v)));
    let mut targets: Vec<(Option<Id>, Graphics)> = Vec::new();
    for v in to {
        if v.is_null() {
            return Err(bad(c, "`to`: null is no view"));
        }
        let (view, g) = view_and_graphics(c, m, &json!({"view": v}), "view")?;
        if let Some(v) = view {
            not_dependent(c, m, v, "graphics")?;
        }
        if (view.is_none() || view != origin) && !targets.iter().any(|(seen, _)| *seen == view) {
            targets.push((view, g));
        }
    }
    if targets.is_empty() {
        return Err(bad(c, "`to` holds only the view they are copied from; name another"));
    }
    let kind = |v: Option<Id>| v.and_then(|v| m.elements.get(v)).map_or(Some(graphics::ViewKind::ThreeD), graphics::ViewKind::of);
    let mut reply = Vec::new();
    let mut changes = Vec::new();
    for (view, was) in targets {
        let mut g = was.clone();
        let mut copied = 0usize;
        for (id, o) in &given.elements {
            // The section box goes by its view's own id, so it is the other view's box there.
            let boxed = source.is_some_and(|v| m.guid(v) == *id);
            let Some(there) = (if boxed { view.map(|v| m.guid(v)) } else { Some(*id) }) else { continue };
            let Some(element) = m.elements.id(there).filter(|e| graphics::draws_in(m, view, *e)) else { continue };
            // Annotation is drawn in its own view alone.
            let own = m.elements.get(element).and_then(|e| m.annotation_plan(e));
            if !boxed && own.is_some_and(|own| view.is_none_or(|v| m.guid(v) != own)) {
                continue;
            }
            let before = g.elements.get(&there).cloned();
            let mut look = o.clone();
            (look.hidden, look.shown) = (false, false);
            // A grid's start and end are its foot and its top in a section, so its heads go to views of the same kind.
            if kind(source) != kind(view) {
                look.heads = None;
            }
            let mut new = if look.is_empty() { before.clone().unwrap_or_default() } else { taken(m, &look, there, before.as_ref()) };
            new.hidden |= hidden && o.hidden;
            if new.is_empty() {
                continue;
            }
            if !look.is_empty() || (hidden && o.hidden) {
                copied += 1;
            }
            g.elements.insert(there, new);
        }
        reply.push((view, copied));
        if g != was {
            changes.push((reply.len() - 1, g));
        }
    }
    for (i, g) in changes {
        let view = put(c, s, reply[i].0, g)?;
        reply[i].0 = Some(view);
    }
    let views: Vec<Value> = reply.iter().map(|(v, n)| json!({"view": v, "copied": n})).collect();
    Ok(json!({"from": source, "views": views}))
}
