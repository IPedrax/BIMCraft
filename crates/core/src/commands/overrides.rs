//! Element graphic overrides given on: one element's to others (`match_overrides`). An override says how a view draws an element;
//! whether the view hides the element is its own, and no command here carries it
//! ([views and graphics](../../../../docs/areas/views-and-graphics.md#copying-graphic-overrides)).

use super::*;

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
