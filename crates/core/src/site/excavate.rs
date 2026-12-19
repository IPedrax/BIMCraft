//! Excavate: a floor, a roof, another toposolid or a component cuts the ground, and the cut can be taken away again
//! ([the site](../../../../docs/areas/site.md#excavate)).
//!
//! A toposolid names what cuts it (`Toposolid::excavated_by`); nothing of it changes but its solid. Each cutter is read as
//! prisms, a ring in plan between two planes (a floor's and a roof's slabs, a toposolid's, a component's box), and each
//! slab of the ground is cut by each: where a prism reaches into it, what is left is the slab under the prism and the
//! slab over it, both between planes still, so a cut ground is slabs as an uncut one is. Its top (`topo::top`: contours,
//! heights) stays the ground's.

use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, flag, only};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Id, Model, Toposolid};
use crate::site::topo::{self, Slab};
use crate::walls::Plane;

/// The most cutters one toposolid has.
pub const MAX_CUTTERS: usize = 256;

/// A solid that cuts: a ring in plan, and the planes it stands between.
pub type Prism = (Vec<P2>, Plane, Plane);

/// Whether an element of this kind can excavate a toposolid.
pub fn cuts(e: &Element) -> bool {
    matches!(e, Element::Floor(_) | Element::Roof(_) | Element::Toposolid(_) | Element::Component(_))
}

/// The toposolid whose cutters cut `t`: itself, or the one it is a sub-division of.
fn ground<'m>(m: &'m Model, t: &'m Toposolid) -> &'m Toposolid {
    topo::host_of(m, t).unwrap_or(t)
}

/// What cuts toposolid `t`, as prisms: its own cutters', or its toposolid's when it is a sub-division, so a sub-division
/// under a cutter is cut too.
pub fn cutters(m: &Model, t: &Toposolid) -> Vec<Prism> {
    let mut out = Vec::new();
    for g in ground(m, t).excavated_by.iter().take(MAX_CUTTERS) {
        let Some(id) = m.elements.id(*g) else { continue };
        match m.elements.get(id) {
            Some(Element::Floor(f)) => out.extend(m.floor_prisms(f)),
            Some(Element::Roof(r)) => out.extend(m.roof_prisms(r)),
            // Another toposolid as it stands before anything cuts it: two that cut each other each lose what they share.
            Some(Element::Toposolid(other)) => out.extend(topo::whole_slabs(m, other).into_iter().map(|s| (s.ring, s.bottom, s.top))),
            Some(Element::Component(_)) => {
                if let crate::bounds::Bounds::Box([lo, hi]) = crate::bounds::primitive(m, id) {
                    let ring = vec![P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])];
                    out.push((ring, Plane::flat(lo[2]), Plane::flat(hi[2])));
                }
            }
            _ => {}
        }
    }
    out
}

/// How far apart two faces must be to count as apart, mm: faces that touch cut nothing of each other.
const TOUCH: f64 = 0.01;

/// `ring` where `f` is 0 or more, when anything of it is.
fn where_over(ring: &[P2], f: impl Fn(P2) -> f64) -> Option<Vec<P2>> {
    let part = geom::clip(ring, f);
    (part.len() >= 3 && geom::area(&part).abs() > 1e-6).then_some(part)
}

/// What is left of `slab` (its ring convex) once the prism `cutter` is cut out of it.
fn less(slab: Slab, cutter: &Prism) -> Vec<Slab> {
    let (ring, low, high) = cutter;
    let over = topo::inside(&slab.ring, ring);
    if over.is_empty() {
        return vec![slab];
    }
    // What is cut keeps the ground's own top to measure its layers from.
    let crust = Some(slab.crust.unwrap_or(slab.top));
    let part = |ring: Vec<P2>, bottom: Plane, top: Plane| Slab { ring, bottom, top, crust };
    let mut out: Vec<Slab> = topo::outside(&slab.ring, &[ring.as_slice()]).into_iter().map(|r| part(r, slab.bottom, slab.top)).collect();
    for piece in over {
        // Where the prism stands over the slab's top (or just touches it), or under its bottom, the slab is whole. Each
        // test and its other side share one line, so no part is taken twice.
        let over = |q: P2| low.at(q) - slab.top.at(q) + TOUCH;
        out.extend(where_over(&piece, over).map(|r| part(r, slab.bottom, slab.top)));
        let Some(under_top) = where_over(&piece, |q| -over(q)) else { continue };
        let under = |q: P2| slab.bottom.at(q) - high.at(q) + TOUCH;
        out.extend(where_over(&under_top, under).map(|r| part(r, slab.bottom, slab.top)));
        let Some(reached) = where_over(&under_top, |q| -under(q)) else { continue };
        // Where it reaches in: the slab under the prism, and the slab over it.
        out.extend(where_over(&reached, |q| low.at(q) - slab.bottom.at(q)).map(|r| part(r, slab.bottom, *low)));
        out.extend(where_over(&reached, |q| slab.top.at(q) - high.at(q)).map(|r| part(r, *high, slab.top)));
    }
    out.retain(|s| s.rise() > 0.01);
    out
}

/// `slabs` less every one of `cutters`.
pub fn cut(slabs: Vec<Slab>, cutters: &[Prism]) -> Vec<Slab> {
    cutters.iter().fold(slabs, |slabs, cutter| slabs.into_iter().flat_map(|s| less(s, cutter)).collect())
}

/// Where the cutters open toposolid `t`'s top: the edges of the pits in plan, each an edge a cutter made (its own
/// outline's, or where one of its faces comes through the top), never one between two pieces of the top.
pub fn outlines(m: &Model, t: &Toposolid) -> Vec<(P2, P2)> {
    let cutters = cutters(m, t);
    if cutters.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (ring, plane) in topo::top(m, t) {
        let on_own = |q: P2| geom::ring_edges(&ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= 0.01);
        for (around, low, high) in &cutters {
            for piece in topo::inside(&ring, around) {
                // Open where the prism's bottom is under the top and its top at the top or over it.
                let under = |q: P2| plane.at(q) - low.at(q) - TOUCH;
                let Some(open) = where_over(&piece, under).and_then(|r| where_over(&r, |q| high.at(q) - plane.at(q) + TOUCH)) else {
                    continue;
                };
                out.extend(geom::ring_edges(&open).filter(|(a, b)| !on_own(P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0))));
            }
        }
    }
    out
}

/// How much the cutters take out of toposolid `t`, mm³.
pub fn volume(m: &Model, t: &Toposolid) -> f64 {
    if ground(m, t).excavated_by.is_empty() {
        return 0.0;
    }
    let whole: f64 = topo::whole_slabs(m, t).iter().map(Slab::volume).sum();
    (whole - topo::volume(m, t)).max(0.0)
}

/// Why element `id` cannot excavate the toposolid `ground` (its GUID `host`), if it cannot.
pub fn refusal(m: &Model, ground: Id, host: Guid, id: Id) -> Option<String> {
    match m.elements.get(id) {
        None => Some(format!("no element {id}")),
        Some(_) if id == ground => Some("a toposolid cannot excavate itself".into()),
        Some(Element::Toposolid(t)) if t.host == Some(host) => Some(format!("{id} is its own sub-division, which cuts it already")),
        Some(e) if !cuts(e) => Some(format!("{id} is a {}: a floor, a roof, a toposolid or a component excavates", e.category())),
        Some(_) => None,
    }
}

/// The `excavate` command.
pub fn excavate(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "excavate";
    only(c, p, &["id", "by", "remove", "clear"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").ok_or_else(|| bad(c, "`id`, the toposolid to excavate, is required"))?)?;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    if t.host.is_some() {
        return Err(bad(c, format!("{id} is a sub-division: excavate its toposolid, and what cuts that cuts it too")));
    }
    let list = |key: &str| -> Result<Option<Vec<Id>>, String> {
        match p.get(key) {
            v if absent(v) => Ok(None),
            Some(Value::Array(a)) if !a.is_empty() && a.len() <= MAX_CUTTERS => {
                a.iter().map(|v| element_id(c, m, v)).collect::<Result<_, _>>().map(Some)
            }
            Some(_) => Err(bad(c, format!("`{key}` is a list of 1 to {MAX_CUTTERS} elements' ids"))),
            None => Ok(None),
        }
    };
    let (by, remove, clear) = (list("by")?, list("remove")?, flag(c, p, "clear")?);
    let host = m.guid(id);
    let mut cutters = t.excavated_by.clone();
    match (by, remove, clear) {
        (Some(by), None, false) => {
            for cutter in by {
                if let Some(why) = refusal(m, id, host, cutter) {
                    return Err(bad(c, why));
                }
                let g = m.guid(cutter);
                if !cutters.contains(&g) {
                    cutters.push(g);
                }
            }
            if cutters.len() > MAX_CUTTERS {
                return Err(bad(c, format!("a toposolid is excavated by {MAX_CUTTERS} elements at most")));
            }
        }
        (None, Some(remove), false) => {
            for cutter in remove {
                let g = m.guid(cutter);
                if !cutters.contains(&g) {
                    return Err(bad(c, format!("{cutter} does not excavate {id}")));
                }
                cutters.retain(|x| *x != g);
            }
        }
        (None, None, true) => cutters.clear(),
        _ => return Err(bad(c, "give `by` [id, …], the elements that cut it, `remove` [id, …], or `clear`: one of them")),
    }
    let mut new = t.clone();
    new.excavated_by = cutters;
    s.model_mut().elements.insert(id, Element::Toposolid(new));
    let m = &s.model;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} went missing as it was excavated")));
    };
    let by: Vec<Id> = t.excavated_by.iter().filter_map(|g| m.elements.id(*g)).collect();
    let round = |mm3: f64| (mm3 / 1e6).round() / 1e3;
    Ok(json!({"id": id, "excavated_by": by, "excavation_m3": round(volume(m, t)), "volume_m3": round(topo::volume(m, t))}))
}
