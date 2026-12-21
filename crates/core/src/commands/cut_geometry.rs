//! Cut Geometry links a target occurrence to a placed component whose family is set to Cut with Voids When Loaded.
//! Its host-cutting voids subtract material in plan, section, 3D and IFC while they reach the target.
//! Uncut Geometry or deletion of either endpoint removes the link.
//!
//! A toposolid takes part too, either way round ([`ground`]): cut by an element, the ground loses that element's solid and
//! keeps the earth over it, as a buried foundation's (it is among the toposolid's `excavated_by`, `excavate` without `open`);
//! cutting a wall, a floor, a ceiling or a roof, that element loses what lies in the ground (the toposolid is among its
//! `joined_by`, as Join Geometry's cutters are).

use super::*;

/// The target and the cutting component a Cut or an Uncut names, by id or GUID, as `target` and `cutter`.
fn pair(c: &str, m: &Model, p: &Value) -> Result<(Id, Id), String> {
    only(c, p, &["target", "cutter"])?;
    let get = |key: &str| match p.get(key) {
        v if absent(v) => Err(bad(
            c,
            format!("`{key}` is required: {}", if key == "target" { "the element to cut" } else { "the component that cuts it" }),
        )),
        Some(v) => element_id(c, m, v),
        None => Err(bad(c, format!("`{key}` is required"))),
    };
    let (target, cutter) = (get("target")?, get("cutter")?);
    if ground(m, target, cutter).is_some() {
        if target == cutter {
            return Err(bad(c, "a toposolid cannot cut itself"));
        }
        return Ok((target, cutter));
    }
    if m.elements.get(target).and_then(Element::void_cuts).is_none() {
        return Err(bad(
            c,
            format!("{} is a {}, Cut Geometry accepts a wall, floor, ceiling, roof or component", m.shown(target), kind(m, target)),
        ));
    }
    if !matches!(m.elements.get(cutter), Some(Element::Component(_))) {
        return Err(bad(
            c,
            format!("{} is a {}, not a component: the cutter is a placed family with voids", m.shown(cutter), kind(m, cutter)),
        ));
    }
    if target == cutter {
        return Err(bad(c, "a component cannot cut itself"));
    }
    Ok((target, cutter))
}

fn kind(m: &Model, id: Id) -> &'static str {
    m.elements.get(id).map_or("nothing", Element::category)
}

/// Which side of a cut a toposolid is on, when one is: `Ground` the toposolid cut (`target`), `Cuts` the toposolid that cuts
/// (`cutter`). A toposolid on both sides is the ground that is cut.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Ground,
    Cuts,
}

fn ground(m: &Model, target: Id, cutter: Id) -> Option<Side> {
    let topo = |id: Id| matches!(m.elements.get(id), Some(Element::Toposolid(_)));
    if topo(target) {
        Some(Side::Ground)
    } else if topo(cutter) {
        Some(Side::Cuts)
    } else {
        None
    }
}

/// Cut or uncut with a toposolid on one side ([`ground`]); its reply.
fn with_ground(s: &mut Session, c: &str, target: Id, cutter: Id, side: Side, uncut: bool) -> R {
    let m = &s.model;
    let (shown, by) = (m.shown(target), m.shown(cutter));
    let g = m.guid(cutter);
    match side {
        Side::Ground => {
            let Some(Element::Toposolid(t)) = m.elements.get(target) else { return Err(bad(c, format!("{shown} is not a toposolid"))) };
            if t.host.is_some() {
                return Err(bad(c, format!("{shown} is a sub-division: cut its toposolid, and what cuts that cuts it too")));
            }
            let cuts_now = t.excavated_by.contains(&g);
            if uncut {
                if !cuts_now {
                    return Err(bad(c, format!("{by} doesn't cut {shown}: there is nothing to uncut")));
                }
                return crate::site::excavate::excavate(s, &json!({"id": target, "remove": [cutter]})).map(|r| reply(target, cutter, &r));
            }
            if cuts_now {
                return Err(bad(c, format!("{by} already cuts {shown}")));
            }
            if let Some(why) = crate::site::excavate::refusal(m, target, m.guid(target), cutter) {
                return Err(bad(c, why));
            }
            // The earth over it stays: a buried cut, as a foundation's.
            crate::site::excavate::excavate(s, &json!({"id": target, "by": [cutter]})).map(|r| reply(target, cutter, &r))
        }
        Side::Cuts => {
            let Some(Element::Toposolid(t)) = m.elements.get(cutter) else { return Err(bad(c, format!("{by} is not a toposolid"))) };
            if t.host.is_some() {
                return Err(bad(c, format!("{by} is a sub-division: cut with its toposolid, which holds it")));
            }
            let Some(list) = m.elements.get(target).filter(|e| e.joinable()).map(Element::joined_by) else {
                return Err(bad(c, format!("{shown} is a {}: a toposolid cuts a wall, a floor, a ceiling or a roof", kind(m, target))));
            };
            let cuts_now = list.contains(&g);
            if uncut != cuts_now {
                return Err(bad(
                    c,
                    if uncut {
                        format!("{by} doesn't cut {shown}: there is nothing to uncut")
                    } else {
                        format!("{by} already cuts {shown}")
                    },
                ));
            }
            if !uncut && let Some(why) = m.curtain_refusal(target) {
                return Err(bad(c, why));
            }
            if let Some(list) = s.model_mut().elements.get_mut(target).and_then(Element::joined_by_mut) {
                list.retain(|x| *x != g);
                if !uncut {
                    list.push(g);
                }
            }
            Ok(json!({"id": target, "cutter": cutter}))
        }
    }
}

/// What `cut_geometry` and `uncut_geometry` say when the ground is cut: the excavation's volumes with the pair.
fn reply(target: Id, cutter: Id, excavated: &Value) -> Value {
    json!({
        "id": target,
        "cutter": cutter,
        "excavation_m3": excavated["excavation_m3"],
        "volume_m3": excavated["volume_m3"],
    })
}

/// Cut Geometry: `target` is cut by component `cutter`'s voids from now on.
pub(super) fn cut_geometry(s: &mut Session, p: &Value) -> R {
    let c = "cut_geometry";
    let m = &s.model;
    let (target, cutter) = pair(c, m, p)?;
    if let Some(side) = ground(m, target, cutter) {
        return with_ground(s, c, target, cutter, side, false);
    }
    if let Some(why) = m.curtain_refusal(target) {
        return Err(bad(c, why));
    }
    let Some(Element::Component(comp)) = m.elements.get(cutter) else { return Err(bad(c, "the cutter is a component")) };
    let (shown, by) = (m.shown(target), m.shown(cutter));
    let Some(f) = m.families.get(&comp.family) else { return Err(bad(c, format!("{by}'s family `{}` isn't loaded", comp.family))) };
    if !f.cut_with_voids_when_loaded {
        return Err(bad(
            c,
            format!(
                "family `{}` isn't set to Cut with Voids When Loaded: turn it on in its options ({{\"name\": \"{}\", \"options\": {{\"cut_with_voids_when_loaded\": true}}}} to `family`), then cut",
                comp.family, comp.family
            ),
        ));
    }
    if m.elements.get(target).and_then(Element::void_cuts).is_some_and(|cuts| cuts.contains(&m.guid(cutter))) {
        return Err(bad(c, format!("{by} already cuts {shown}")));
    }
    if m.hosted_voids(target).iter().any(|(id, _)| *id == cutter) {
        return Err(bad(c, format!("{by} stands on a face of {shown} and already cuts it as its host")));
    }
    let voids = m.target_voids(comp, m.wall(target).is_none());
    if voids.is_empty() {
        return Err(bad(
            c,
            format!(
                "{by} has no void to cut with: family `{}` needs a void form that cuts a host (`cuts` `both` or `host`; one that cuts `forms` only cuts the family's own)",
                comp.family
            ),
        ));
    }
    if !crate::view3d::takes_from_target(m, target, &voids)? {
        return Err(bad(c, format!("{by}'s voids don't pass into {shown}: move it so they meet the target, then cut")));
    }
    let g = m.guid(cutter);
    if let Some(cuts) = s.model_mut().elements.get_mut(target).and_then(Element::void_cuts_mut) {
        cuts.push(g);
    }
    Ok(json!({"id": target, "cutter": cutter}))
}

/// Uncut Geometry: `target` is no longer cut by component `cutter`.
pub(super) fn uncut_geometry(s: &mut Session, p: &Value) -> R {
    let c = "uncut_geometry";
    let m = &s.model;
    let (target, cutter) = pair(c, m, p)?;
    if let Some(side) = ground(m, target, cutter) {
        return with_ground(s, c, target, cutter, side, true);
    }
    let g = m.guid(cutter);
    if !m.elements.get(target).and_then(Element::void_cuts).is_some_and(|cuts| cuts.contains(&g)) {
        return Err(bad(c, format!("{} doesn't cut {} by Cut Geometry: there is nothing to uncut", m.shown(cutter), m.shown(target))));
    }
    if let Some(cuts) = s.model_mut().elements.get_mut(target).and_then(Element::void_cuts_mut) {
        cuts.retain(|x| *x != g);
    }
    Ok(json!({"id": target, "cutter": cutter}))
}
