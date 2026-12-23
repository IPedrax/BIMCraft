//! Excavate: a floor, a roof, a wall, a footing (isolated or strip), a structural column, another toposolid or a component
//! cuts the ground, and the cut can be taken away again ([the site](../../../../docs/areas/site.md#excavate)).
//!
//! A toposolid names what cuts it (`Toposolid::excavated_by`); nothing of it changes but its solid. Each cutter is read as
//! prisms, a ring in plan between two planes (a floor's and a roof's slabs, a toposolid's, a component's box), and each
//! slab of the ground is cut by each: where a prism reaches into it, what is left is the slab under the prism and the
//! slab over it, both between planes still, so a cut ground is slabs as an uncut one is. Its top (`topo::top`: contours,
//! heights) stays the ground's. A cutter that digs the ground open (`Toposolid::dug_open`) takes the ground over it too,
//! as a pit is dug; one the ground is filled under (`filled_under`) has ground brought in up to its underside where it
//! stands over the ground. A cutter whose underside reaches deeper than the ground's own bottom has the ground carried down
//! round it first ([`deepened`]): the type's thickness under it and beside it, so a pit has sides and a floor of earth all
//! the way down and never opens through the ground's bottom.
//!
//! A sloped excavation (`excavate` with `slope`) is another thing: it keeps nothing, and reshapes the ground's top
//! ([`sloped`]): level with the cutter's underside under it, and from its outline out a side at the slope asked for
//! until that meets the ground as it lay.

use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, flag, hundredth, num, only};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_SPLIT_LINES, Model, SplitLine, TOL, Toposolid};
use crate::site::topo::{self, Slab};
use crate::walls::Plane;

/// The most cutters one toposolid has.
pub const MAX_CUTTERS: usize = 256;

/// A solid that cuts: a ring in plan, and the planes it stands between.
pub type Prism = (Vec<P2>, Plane, Plane);

/// Whether an element of this kind can excavate a toposolid.
pub fn cuts(e: &Element) -> bool {
    matches!(
        e,
        Element::Floor(_)
            | Element::Roof(_)
            | Element::Toposolid(_)
            | Element::Component(_)
            | Element::Wall(_)
            | Element::StripFooting(_)
            | Element::Footing(_)
            | Element::StructuralColumn(_)
    )
}

/// The toposolid whose cutters cut `t`: itself, or the one it is a sub-division of.
fn ground<'m>(m: &'m Model, t: &'m Toposolid) -> &'m Toposolid {
    topo::host_of(m, t).unwrap_or(t)
}

/// Element `id` as the prisms it cuts with: a floor's and a roof's slabs, a wall's solid (its openings left in, so the
/// ground stays out of a door's hole only where the wall is), a strip footing's run, an isolated footing's and a structural
/// column's outline from its base to its top, another toposolid's as it stands before anything cuts it (two that cut each
/// other each lose what they share), a component's box.
pub fn prisms(m: &Model, id: Id) -> Vec<Prism> {
    match m.elements.get(id) {
        Some(Element::Floor(f)) => m.floor_prisms(f),
        Some(Element::Roof(r)) => m.roof_prisms(r),
        Some(Element::Wall(_)) => crate::walls::prisms(m, id, false).into_iter().map(|p| (p.ring, p.bottom, p.top)).collect(),
        Some(e @ Element::StripFooting(_)) => m.run_geom(e).map(|g| g.prism()).into_iter().collect(),
        Some(e @ (Element::Footing(_) | Element::StructuralColumn(_))) => {
            let attached = crate::walls::column_prisms(m, e);
            if !attached.is_empty() {
                return attached.into_iter().map(|p| (p.ring, p.bottom, p.top)).collect();
            }
            let (low, high) = m.column_span(e);
            let ring = m.column_outline(e);
            if ring.len() < 3 || high - low <= 0.0 { Vec::new() } else { vec![(ring, Plane::flat(low), Plane::flat(high))] }
        }
        Some(Element::Toposolid(other)) => topo::whole_slabs(m, other).into_iter().map(|s| (s.ring, s.bottom, s.top)).collect(),
        Some(Element::Component(_)) => match crate::bounds::primitive(m, id) {
            crate::bounds::Bounds::Box([lo, hi]) => {
                let ring = vec![P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])];
                vec![(ring, Plane::flat(lo[2]), Plane::flat(hi[2]))]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Over everything a model holds: the top of a prism that digs the ground open.
const SKY: f64 = 4.0 * crate::model::MAX_COORD;

/// What cuts toposolid `t`, as prisms: its own cutters', or its toposolid's when it is a sub-division, so a sub-division
/// under a cutter is cut too. One that digs the ground open reaches up past everything.
pub fn cutters(m: &Model, t: &Toposolid) -> Vec<Prism> {
    let g = ground(m, t);
    let mut out = Vec::new();
    for guid in g.excavated_by.iter().take(MAX_CUTTERS) {
        let Some(id) = m.elements.id(*guid) else { continue };
        let open = g.dug_open.contains(guid);
        out.extend(prisms(m, id).into_iter().map(|(ring, low, high)| (ring, low, if open { Plane::flat(SKY) } else { high })));
    }
    out
}

/// The undersides toposolid `t` is filled up to: each a ring in plan and the plane over it, of the cutters it is filled
/// under (its toposolid's when it is a sub-division).
pub fn fillers(m: &Model, t: &Toposolid) -> Vec<(Vec<P2>, Plane)> {
    let g = ground(m, t);
    let mut out = Vec::new();
    for guid in g.filled_under.iter().take(MAX_CUTTERS) {
        let Some(id) = m.elements.id(*guid) else { continue };
        out.extend(prisms(m, id).into_iter().map(|(ring, low, _)| (ring, low)));
    }
    out
}

/// `slab` (its ring convex) with ground brought in under `filler`: where that stands over the slab's top, a fill from the
/// top up to its underside. The ground under the fill keeps its own layers; the fill is made of the structural ones
/// ([`topo::fill_layers`]). A fill already brought in is raised as it is.
fn raised(slab: Slab, filler: &(Vec<P2>, Plane)) -> Vec<Slab> {
    let (ring, low) = filler;
    let over = topo::inside(&slab.ring, ring);
    if over.is_empty() {
        return vec![slab];
    }
    let part = |ring: Vec<P2>| Slab { ring, ..slab.clone() };
    let mut out: Vec<Slab> = topo::outside(&slab.ring, &[ring.as_slice()]).into_iter().map(part).collect();
    for piece in over {
        let gap = |q: P2| low.at(q) - slab.top.at(q) - TOUCH;
        if let Some(r) = where_over(&piece, gap) {
            if slab.fill {
                out.push(Slab { ring: r, top: *low, ..slab.clone() });
            } else {
                out.push(Slab { ring: r.clone(), bottom: slab.top, top: *low, crust: None, fill: true });
                out.push(part(r));
            }
        }
        out.extend(where_over(&piece, |q| -gap(q)).map(part));
    }
    out
}

/// `slabs` with ground brought in under every one of `fillers`.
pub fn filled(slabs: Vec<Slab>, fillers: &[(Vec<P2>, Plane)]) -> Vec<Slab> {
    fillers.iter().fold(slabs, |slabs, filler| slabs.into_iter().flat_map(|s| raised(s, filler)).collect())
}

/// Toposolid `t`'s slabs, `whole` as nothing excavates them, made ready for its cutters: filled under those it is filled
/// under, then carried down round those that dig deeper than its bottom ([`deepened`]).
pub fn prepared(m: &Model, t: &Toposolid, whole: Vec<Slab>) -> Vec<Slab> {
    let fillers = fillers(m, t);
    let whole = if fillers.is_empty() { whole } else { filled(whole, &fillers) };
    // A sub-division lies on its toposolid's top; only the toposolid itself is carried down.
    if t.host.is_some() {
        return whole;
    }
    let cutters = cutters(m, t);
    if cutters.is_empty() { whole } else { deepened(whole, &cutters, m.toposolid_thickness(t)) }
}

/// Toposolid `t`'s slabs, `whole` as nothing excavates them, once its cutters have filled and cut them: filled first, so
/// what is brought in under a cutter stops at its underside, and carried down where a cutter digs past its bottom.
pub fn dug(m: &Model, t: &Toposolid, whole: Vec<Slab>) -> Vec<Slab> {
    let ready = prepared(m, t, whole);
    let cutters = cutters(m, t);
    if cutters.is_empty() { ready } else { cut(ready, &cutters) }
}

/// The most slabs carrying the ground down may add, all cutters together.
const MAX_DEEPENED: usize = 20_000;

/// `slabs` carried down round each of `cutters` that reaches the ground's bottom: under its outline grown by `thickness`,
/// where the bottom lies at the cutter's lowest point or over it, from there down to `thickness` under that point, level.
/// What is cut away then leaves earth `thickness` thick under the cut and beside it, as the ground follows its top its
/// thickness under it, where the dig would have opened through it; a dig that ends inside the ground leaves it as it is.
/// The deepest cutters first; where two would carry the same ground down, the first has it, so nothing is counted twice. A
/// thickness of nothing carries nothing down.
pub fn deepened(slabs: Vec<Slab>, cutters: &[Prism], thickness: f64) -> Vec<Slab> {
    if !(thickness.is_finite() && thickness > 0.0) {
        return slabs;
    }
    // Each cutter's convex pieces, grown, and the level its ground is carried down to.
    let mut regions: Vec<(Vec<P2>, f64, f64)> = Vec::new();
    for (ring, low, _) in cutters {
        let Some(deepest) = ring.iter().map(|q| low.at(*q)).min_by(f64::total_cmp) else { continue };
        for piece in crate::walls::convex_pieces(ring) {
            let piece = if geom::area(&piece) < 0.0 { piece.into_iter().rev().collect() } else { piece };
            let grown = geom::grow(&piece, thickness);
            if grown.len() >= 3 && grown.iter().all(|q| q.0.is_finite() && q.1.is_finite()) {
                regions.push((grown, deepest, deepest - thickness));
            }
        }
    }
    regions.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut added: Vec<Slab> = Vec::new();
    let mut taken: Vec<Vec<P2>> = Vec::new();
    for (region, deepest, floor) in &regions {
        let bottom = Plane::flat(*floor);
        // A fill stands on the ground's top, never at its bottom.
        for slab in slabs.iter().filter(|s| !s.fill) {
            if added.len() >= MAX_DEEPENED {
                break;
            }
            // Only where the dig reaches the ground's bottom.
            if slab.ring.iter().all(|q| slab.bottom.at(*q) < deepest - TOUCH) {
                continue;
            }
            let earlier: Vec<&[P2]> = taken.iter().map(Vec::as_slice).collect();
            for piece in topo::inside(&slab.ring, region) {
                for piece in topo::outside(&piece, &earlier) {
                    // Where the slab's bottom lies at the cutter's lowest point or over it.
                    let Some(piece) = where_over(&piece, |q| slab.bottom.at(q) - deepest + TOUCH) else { continue };
                    added.push(Slab { ring: piece, bottom, top: slab.bottom, crust: Some(slab.crust.unwrap_or(slab.top)), fill: false });
                }
            }
        }
        taken.push(region.clone());
    }
    let mut out = slabs;
    out.extend(added.into_iter().filter(|s| s.rise() > 0.01));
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
    let part = |ring: Vec<P2>, bottom: Plane, top: Plane| Slab { ring, bottom, top, crust, fill: slab.fill };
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
    for piece in topo::top(m, t) {
        let on_own = |q: P2| geom::ring_edges(&piece.0).any(|(a, b)| geom::dist_to_segment(q, a, b) <= 0.01);
        for open in opened(&piece, &cutters) {
            out.extend(geom::ring_edges(&open).filter(|(a, b)| !on_own(P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0))));
        }
    }
    out
}

/// Where `cutters` open a piece of a top, in convex rings: where a prism's bottom is under the top, and its own top at the
/// top or over it.
fn opened((ring, plane): &topo::Piece, cutters: &[Prism]) -> Vec<Vec<P2>> {
    let mut out = Vec::new();
    for (around, low, high) in cutters {
        for piece in topo::inside(ring, around) {
            let under = |q: P2| plane.at(q) - low.at(q) - TOUCH;
            out.extend(where_over(&piece, under).and_then(|r| where_over(&r, |q| high.at(q) - plane.at(q) + TOUCH)));
        }
    }
    out
}

/// The open part of toposolid `t`'s top: what a line on the ground, a contour or a fold, isn't drawn over.
pub struct Pits {
    /// Each a convex ring, counter-clockwise, with the box round it: its least corner and its greatest.
    rings: Vec<(Vec<P2>, P2, P2)>,
}

impl Pits {
    pub fn of(m: &Model, t: &Toposolid) -> Pits {
        let cutters = cutters(m, t);
        if cutters.is_empty() {
            return Pits { rings: Vec::new() };
        }
        let boxed = |mut ring: Vec<P2>| {
            if geom::area(&ring) < 0.0 {
                ring.reverse();
            }
            let lo = ring.iter().fold(P2(f64::INFINITY, f64::INFINITY), |b, q| P2(b.0.min(q.0), b.1.min(q.1)));
            let hi = ring.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |b, q| P2(b.0.max(q.0), b.1.max(q.1)));
            (ring, lo, hi)
        };
        Pits { rings: topo::top(m, t).iter().flat_map(|piece| opened(piece, &cutters)).map(boxed).collect() }
    }

    /// The stretches of a–b that are on the ground still, each from and to as parts of its length, 0 to 1.
    pub fn clear(&self, a: P2, b: P2) -> Vec<(f64, f64)> {
        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
        let mut over: Vec<(f64, f64)> = Vec::new();
        for (ring, least, most) in &self.rings {
            if least.0 > hi.0 || least.1 > hi.1 || most.0 < lo.0 || most.1 < lo.1 {
                continue;
            }
            // Inside a convex ring: to the left of each of its edges.
            let mut span = (0.0f64, 1.0f64);
            for (p, q) in geom::ring_edges(ring) {
                let way = (q - p).unit();
                let (from, to) = (way.cross(a - p), way.cross(b - p));
                if from < 0.0 && to < 0.0 {
                    span = (1.0, 0.0);
                } else if from < 0.0 {
                    span.0 = span.0.max(from / (from - to));
                } else if to < 0.0 {
                    span.1 = span.1.min(from / (from - to));
                }
            }
            if span.1 > span.0 {
                over.push(span);
            }
        }
        over.sort_by(|x, y| x.0.total_cmp(&y.0));
        let least = TOL / a.dist(b).max(TOL);
        let (mut out, mut at) = (Vec::new(), 0.0);
        for (from, to) in over.into_iter().chain([(1.0, 1.0)]) {
            if from - at > least {
                out.push((at, from));
            }
            at = f64::max(at, to);
        }
        out
    }
}

/// How much the cutters take out of toposolid `t`, mm³: of it as it stands filled under them and carried down round them.
pub fn volume(m: &Model, t: &Toposolid) -> f64 {
    if ground(m, t).excavated_by.is_empty() {
        return 0.0;
    }
    let whole: f64 = prepared(m, t, topo::whole_slabs(m, t)).iter().map(Slab::volume).sum();
    (whole - topo::volume(m, t)).max(0.0)
}

/// How much ground is brought in under the cutters toposolid `t` is filled under, mm³.
pub fn fill_volume(m: &Model, t: &Toposolid) -> f64 {
    let fillers = fillers(m, t);
    if fillers.is_empty() {
        return 0.0;
    }
    let whole = topo::whole_slabs(m, t);
    let before: f64 = whole.iter().map(Slab::volume).sum();
    (filled(whole, &fillers).iter().map(Slab::volume).sum::<f64>() - before).max(0.0)
}

/// Why element `id` cannot excavate the toposolid `ground` (its GUID `host`), if it cannot.
pub fn refusal(m: &Model, ground: Id, host: Guid, id: Id) -> Option<String> {
    match m.elements.get(id) {
        None => Some(format!("no element {id}")),
        Some(_) if id == ground => Some("a toposolid cannot excavate itself".into()),
        Some(Element::Toposolid(t)) if t.host == Some(host) => Some(format!("{id} is its own sub-division, which cuts it already")),
        Some(e) if !cuts(e) => Some(format!(
            "{id} is a {}: a floor, a roof, a wall, a footing, a strip footing, a structural column, a toposolid or a component \
             excavates",
            e.category()
        )),
        Some(_) => None,
    }
}

/// The `excavate` command.
pub fn excavate(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "excavate";
    only(c, p, &["id", "by", "remove", "clear", "open", "fill", "slope"])?;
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
    let (open, fill, slope) = (flag(c, p, "open")?, flag(c, p, "fill")?, num(c, p, "slope")?);
    if by.is_none() && (open || fill || slope.is_some()) {
        return Err(bad(c, "`open`, `fill` and `slope` say how the elements of `by` cut: give `by` [id, …] with them"));
    }
    let host = m.guid(id);
    if let Some(by) = &by {
        for cutter in by {
            if let Some(why) = refusal(m, id, host, *cutter) {
                return Err(bad(c, why));
            }
        }
    }
    if let (Some(by), Some(slope)) = (&by, slope) {
        if open {
            return Err(bad(c, "a sloped excavation is open to the air as it is: leave `open` out with `slope`"));
        }
        return sloped(s, c, id, by, slope, fill);
    }
    let (mut cutters, mut opened, mut filled_under) = (t.excavated_by.clone(), t.dug_open.clone(), t.filled_under.clone());
    match (by, remove, clear) {
        (Some(by), None, false) => {
            // Each takes the way of cutting this call gives it, whatever it had.
            for cutter in by {
                let g = m.guid(cutter);
                for (list, on) in [(&mut cutters, true), (&mut opened, open), (&mut filled_under, fill)] {
                    list.retain(|x| *x != g);
                    if on {
                        list.push(g);
                    }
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
                for list in [&mut cutters, &mut opened, &mut filled_under] {
                    list.retain(|x| *x != g);
                }
            }
        }
        (None, None, true) => {
            cutters.clear();
            opened.clear();
            filled_under.clear();
        }
        _ => return Err(bad(c, "give `by` [id, …], the elements that cut it, `remove` [id, …], or `clear`: one of them")),
    }
    let mut new = t.clone();
    (new.excavated_by, new.dug_open, new.filled_under) = (cutters, opened, filled_under);
    s.model_mut().elements.insert(id, Element::Toposolid(new));
    let m = &s.model;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} went missing as it was excavated")));
    };
    let ids = |of: &[Guid]| -> Vec<Id> { of.iter().filter_map(|g| m.elements.id(*g)).collect() };
    let round = |mm3: f64| (mm3 / 1e6).round() / 1e3;
    Ok(json!({
        "id": id,
        "excavated_by": ids(&t.excavated_by),
        "dug_open": ids(&t.dug_open),
        "filled_under": ids(&t.filled_under),
        "excavation_m3": round(volume(m, t)),
        "fill_m3": round(fill_volume(m, t)),
        "volume_m3": round(topo::volume(m, t)),
    }))
}

/// How far a sloped excavation's side may run before it meets the ground, mm.
const REACH: f64 = 200_000.0;

/// The most places round the cutters' outlines a sloped excavation's side is worked out at.
const MAX_STATIONS: usize = 400;

/// The outline element `id` stands on in plan, for a sloped excavation: a floor's, a roof's and a toposolid's own, a
/// component's box. Counter-clockwise.
fn footprint(m: &Model, id: Id) -> Vec<P2> {
    let ring = match m.elements.get(id) {
        Some(Element::Floor(f)) => f.boundary.clone(),
        Some(Element::Roof(r)) => r.boundary.clone(),
        Some(Element::Toposolid(t)) => t.boundary.clone(),
        _ => prisms(m, id).into_iter().next().map(|(ring, _, _)| ring).unwrap_or_default(),
    };
    if geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring }
}

/// The nearest point of `ring`'s edges to `q`, and how far.
fn nearest(ring: &[P2], q: P2) -> (P2, f64) {
    geom::ring_edges(ring)
        .map(|(a, b)| {
            let along = b - a;
            let len2 = along.dot(along);
            let t = if len2 > 0.0 { ((q - a).dot(along) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let on = a + along * t;
            (on, on.dist(q))
        })
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .unwrap_or((q, f64::INFINITY))
}

/// One cutter of a sloped excavation: its outline, and its underside's planes over the rings they are over.
struct Pad {
    id: Id,
    ring: Vec<P2>,
    under: Vec<(Vec<P2>, Plane)>,
}

impl Pad {
    /// Its underside's height at `q`: of the piece `q` is over, else of the nearest.
    fn under_at(&self, q: P2) -> f64 {
        self.under
            .iter()
            .map(|(ring, low)| (if geom::contains(ring, q) { 0.0 } else { nearest(ring, q).1 }, low.at(q)))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map_or(0.0, |x| x.1)
    }

    /// How far `q` is from it in plan (0 over it), and its underside's height at the nearest point of it.
    fn from(&self, q: P2) -> (f64, f64) {
        if geom::contains(&self.ring, q) {
            return (0.0, self.under_at(q));
        }
        let (on, d) = nearest(&self.ring, q);
        (d, self.under_at(on))
    }
}

/// How high the ground stands at `q` once it is graded to `pads` at `slope` (rise over run): the ground as it lay
/// (`natural`), held under each pad's underside and the side climbing from it, and with `fill` over the side falling
/// from it.
fn graded(pads: &[Pad], slope: f64, fill: bool, q: P2, natural: f64) -> f64 {
    let mut z = natural;
    for pad in pads {
        let (d, under) = pad.from(q);
        let (low, high) = (under - slope * d, under + slope * d);
        if natural > high {
            z = z.min(high);
        } else if fill && natural < low {
            z = z.max(low);
        }
    }
    z
}

/// From `from` on edge `e` of `ring`, round it forward or back: the first place where `changed` is so no more, when one
/// is within [`REACH`]. Where a side that ran out at the ground's edge ends along that edge.
fn along_edge(ring: &[P2], e: usize, from: P2, forward: bool, changed: &dyn Fn(P2) -> bool) -> Option<P2> {
    let n = ring.len();
    let (mut here, mut walked) = (from, 0.0);
    let mut k = if forward { (e + 1) % n } else { e };
    for _ in 0..n {
        let target = *ring.get(k)?;
        let len = here.dist(target);
        let steps = (len / 250.0).ceil().max(1.0) as usize;
        let mut prev = here;
        for j in 1..=steps {
            let q = here + (target - here) * (j as f64 / steps as f64);
            if !changed(q) {
                let (mut a, mut b) = (prev, q);
                for _ in 0..40 {
                    let mid = (a + b) * 0.5;
                    if changed(mid) { a = mid } else { b = mid }
                }
                return Some(b);
            }
            prev = q;
        }
        walked += len;
        if walked > REACH {
            return None;
        }
        here = target;
        k = if forward { (k + 1) % n } else { (k + n - 1) % n };
    }
    None
}

/// The sloped excavation: the top of toposolid `id` reshaped to the elements of `by`, its sides at `slope` percent.
fn sloped(s: &mut Session, c: &str, id: Id, by: &[Id], slope: f64, fill: bool) -> Result<Value, String> {
    if !(slope.is_finite() && (1.0..=1000.0).contains(&slope)) {
        return Err(bad(c, format!("`slope` is percent, 1 to 1000 (100 is 1 up for 1 along), not {slope}")));
    }
    let k = slope / 100.0;
    let m = &s.model;
    let mut f = m.shapeable(id).map_err(|e| bad(c, format!("{id}: {e}")))?;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    let at = |p: P2| format!("({:.0}, {:.0})", p.0, p.1);
    // The ground as it lies, read from its top's pieces.
    let pieces = topo::whole_top(m, t);
    let boxes: Vec<[P2; 2]> = pieces
        .iter()
        .map(|(ring, _)| {
            ring.iter().fold([P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)], |[lo, hi], q| {
                [P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))]
            })
        })
        .collect();
    let natural = |q: P2| -> Option<f64> {
        let mut near: Option<(f64, f64)> = None;
        for ((ring, plane), [lo, hi]) in pieces.iter().zip(&boxes) {
            if q.0 < lo.0 - TOL || q.1 < lo.1 - TOL || q.0 > hi.0 + TOL || q.1 > hi.1 + TOL {
                continue;
            }
            if geom::contains(ring, q) {
                return Some(plane.at(q));
            }
            let d = nearest(ring, q).1;
            if d <= TOL && near.is_none_or(|(best, _)| d < best) {
                near = Some((d, plane.at(q)));
            }
        }
        near.map(|x| x.1)
    };
    let on_edge = |ring: &[P2], q: P2| geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    let on_ground = |q: P2| {
        (geom::contains(&f.boundary, q) || on_edge(&f.boundary, q)) && !f.openings.iter().any(|o| geom::contains(o, q) && !on_edge(o, q))
    };
    let mut pads = Vec::new();
    for cutter in by {
        let ring = footprint(m, *cutter);
        let under: Vec<(Vec<P2>, Plane)> = prisms(m, *cutter).into_iter().map(|(ring, low, _)| (ring, low)).collect();
        if ring.len() < 3 || under.is_empty() {
            return Err(bad(c, format!("{cutter} has no outline to slope the ground from")));
        }
        if let Some(q) = ring.iter().find(|q| !on_ground(**q)) {
            return Err(bad(
                c,
                format!(
                    "{cutter} stands off the toposolid at {}: a sloped excavation needs the whole of it over the ground; move it, \
                     or leave `slope` out for a vertical cut",
                    at(*q)
                ),
            ));
        }
        pads.push(Pad { id: *cutter, ring, under });
    }
    // How far along the ray from `from` towards `n` the ground's outline or a hole in it is met.
    let edge_at = |from: P2, n: P2| -> f64 {
        std::iter::once(&f.boundary)
            .chain(&f.openings)
            .flat_map(|r| geom::ring_edges(r))
            .filter_map(|(a, b)| {
                let (e, w) = (b - a, a - from);
                let det = n.0 * e.1 - n.1 * e.0;
                if det.abs() < 1e-12 {
                    return None;
                }
                let (along, on) = ((w.0 * e.1 - w.1 * e.0) / det, (w.0 * n.1 - w.1 * n.0) / det);
                (along > TOL && (-1e-9..=1.0 + 1e-9).contains(&on)).then_some(along)
            })
            .fold(REACH * 2.0, f64::min)
    };
    // The places round each outline: its corners, and points between them no further apart than `step`.
    let around: f64 = pads.iter().map(|p| geom::ring_edges(&p.ring).map(|(a, b)| a.dist(b)).sum::<f64>()).sum();
    let corners: usize = pads.iter().map(|p| p.ring.len()).sum();
    if corners > MAX_STATIONS {
        return Err(bad(c, format!("the outlines to slope from have {corners} corners, more than {MAX_STATIONS}")));
    }
    let step = (around / (MAX_STATIONS - corners).max(1) as f64).max(1500.0);
    // Each new point of the shape: where, and how high.
    let mut points: Vec<(P2, f64)> = Vec::new();
    let mut lines: Vec<(P2, P2)> = Vec::new();
    let (mut lowered, mut raised) = (0usize, 0usize);
    for pad in &pads {
        let n = pad.ring.len();
        let normal = |a: P2, b: P2| {
            let e = b - a;
            let len = e.0.hypot(e.1);
            if len > 0.0 { P2(e.1 / len, -e.0 / len) } else { P2(0.0, 0.0) }
        };
        // The stations in order round the ring: each its place and the way out from there.
        let mut stations: Vec<(P2, P2)> = Vec::new();
        for i in 0..n {
            let (prev, here, next) = (pad.ring[(i + n - 1) % n], pad.ring[i], pad.ring[(i + 1) % n]);
            let (before, after) = (normal(prev, here), normal(here, next));
            let both = before + after;
            let len = both.0.hypot(both.1);
            stations.push((here, if len > 1e-6 { P2(both.0 / len, both.1 / len) } else { after }));
            let parts = (here.dist(next) / step).ceil().max(1.0) as usize;
            for j in 1..parts {
                stations.push((here + (next - here) * (j as f64 / parts as f64), after));
            }
        }
        let mut inner: Vec<P2> = Vec::new();
        let mut outer: Vec<Option<P2>> = Vec::new();
        // The stations whose side ran out at the ground's edge before it met the ground.
        let mut ran_out: Vec<usize> = Vec::new();
        for (here, out) in &stations {
            let Some(lies) = natural(*here) else {
                return Err(bad(c, format!("{} stands off the toposolid at {}", pad.id, at(*here))));
            };
            let z = graded(&pads, k, fill, *here, lies);
            if z < lies - 0.5 {
                lowered += 1;
            } else if z > lies + 0.5 {
                raised += 1;
            }
            inner.push(*here);
            points.push((*here, z));
            if (z - lies).abs() <= 0.5 {
                outer.push(None);
                continue;
            }
            // Out along the ray until the side meets the ground as it lay, or the ground ends.
            let end = edge_at(*here, *out);
            let changed =
                |d: f64| natural(*here + *out * d).is_some_and(|g| (graded(&pads, k, fill, *here + *out * d, g) - g).abs() > 0.001);
            let stride = ((z - lies).abs() / k / 8.0).clamp(50.0, 1000.0);
            let (mut lo, mut hi) = (0.0, f64::NAN);
            let mut d = stride;
            while d < end.min(REACH) {
                if !changed(d) {
                    hi = d;
                    break;
                }
                lo = d;
                d += stride;
            }
            let daylit = !hi.is_nan();
            let met = if hi.is_nan() {
                if end > REACH {
                    return Err(bad(
                        c,
                        format!(
                            "the side from {} at {slope} % does not meet the ground within {} m: give a steeper `slope`",
                            at(*here),
                            REACH / 1000.0
                        ),
                    ));
                }
                // The ground ends first: the side stops at its edge.
                end
            } else {
                for _ in 0..40 {
                    let mid = (lo + hi) / 2.0;
                    if changed(mid) { lo = mid } else { hi = mid }
                }
                hi
            };
            let there = *here + *out * met;
            // In a notch of the outline a ray runs towards another stretch of it: the sides from there shape that ground.
            let own = nearest(&pad.ring, there).1;
            if met <= 1.0 || own < met * 0.98 {
                outer.push(None);
                continue;
            }
            let Some(lies) = natural(there) else {
                outer.push(None);
                continue;
            };
            // Where the side meets the ground it is the ground; at the ground's edge it is as high as it got.
            points.push((there, if daylit { lies } else { graded(&pads, k, fill, there, lies) }));
            if !daylit {
                ran_out.push(outer.len());
            }
            outer.push(Some(there));
        }
        // The fold lines: round the outline, out along each ray, and round where the sides end.
        let count = inner.len();
        for i in 0..count {
            let j = (i + 1) % count;
            lines.push((inner[i], inner[j]));
        }
        for i in 0..count {
            if let Some(o) = outer[i] {
                lines.push((inner[i], o));
            }
        }
        // Where a side ran out at the ground's edge next to one that did not, the graded ground ends somewhere along
        // that edge: a point there, the ground's own height, which the line round the sides' ends runs through.
        let rings: Vec<&Vec<P2>> = std::iter::once(&f.boundary).chain(&f.openings).collect();
        let still = |q: P2| natural(q).is_some_and(|g| (graded(&pads, k, fill, q, g) - g).abs() > 0.001);
        let mut after: Vec<Option<P2>> = vec![None; count];
        let mut before: Vec<Option<P2>> = vec![None; count];
        for &i in &ran_out {
            let Some(there) = outer[i] else { continue };
            let Some((ring, e)) = rings.iter().find_map(|ring| {
                (0..ring.len()).find(|&e| geom::dist_to_segment(there, ring[e], ring[(e + 1) % ring.len()]) <= 0.01).map(|e| (*ring, e))
            }) else {
                continue;
            };
            for (j, slot) in [((i + 1) % count, &mut after), ((i + count - 1) % count, &mut before)] {
                if ran_out.contains(&j) {
                    continue;
                }
                let towards = outer[j].unwrap_or(inner[j]) - there;
                let forward = (ring[(e + 1) % ring.len()] - ring[e]).dot(towards) > 0.0;
                if let Some(w) = along_edge(ring, e, there, forward, &still)
                    && let Some(lies) = natural(w)
                {
                    points.push((w, lies));
                    slot[i] = Some(w);
                }
            }
        }
        let edge_of_ground = |q: P2| rings.iter().any(|ring| on_edge(ring, q));
        for i in 0..count {
            let j = (i + 1) % count;
            if outer[i].is_none() && outer[j].is_none() {
                continue;
            }
            // From this station's end to the next's, by way of the points on the ground's edge between them. A stretch
            // along the ground's edge is that edge, and needs no fold.
            let way: Vec<P2> = [Some(outer[i].unwrap_or(inner[i])), after[i], before[j], Some(outer[j].unwrap_or(inner[j]))]
                .into_iter()
                .flatten()
                .collect();
            for pair in way.windows(2) {
                if !(edge_of_ground(pair[0]) && edge_of_ground(pair[1])) {
                    lines.push((pair[0], pair[1]));
                }
            }
        }
    }
    // The ground's own points and its corners where the grading passes over them take its height there.
    let mut moved = 0usize;
    let own: Vec<P2> = f.shape.points.iter().map(|x| x.at).chain(f.boundary.iter().chain(f.openings.iter().flatten()).copied()).collect();
    let mut reset: Vec<(P2, f64)> = Vec::new();
    for q in own {
        let Some(lies) = natural(q) else { continue };
        let z = graded(&pads, k, fill, q, lies);
        if (z - lies).abs() > 0.5 {
            reset.push((q, z));
            moved += 1;
        }
    }
    // New points first, each once: one within 2 mm of another is that one.
    let mut placed: Vec<(P2, f64)> = Vec::new();
    let place = |placed: &mut Vec<(P2, f64)>, q: P2, z: f64| -> P2 {
        match placed.iter().find(|(x, _)| x.dist(q) <= 2.0) {
            Some((x, _)) => *x,
            None => {
                placed.push((q, z));
                q
            }
        }
    };
    for (q, z) in reset.iter().chain(&points) {
        place(&mut placed, *q, *z);
    }
    let snap = |q: P2| placed.iter().find(|(x, _)| x.dist(q) <= 2.0).map_or(q, |(x, _)| *x);
    // A point of the ground within 2 mm of a new one gives way to it.
    f.shape.points.retain(|x| placed.iter().all(|(q, _)| q.dist(x.at) > 2.0 || q.dist(x.at) <= TOL));
    let added = placed.len();
    for (q, z) in &placed {
        super::grade::set(m, &mut f, *q, *z);
    }
    // The new fold lines, none crossing another, the ground's outline or a hole; a fold of the ground a new one crosses
    // gives way.
    let cross = |a: P2, b: P2, c2: P2, d: P2| super::grade::crossing(a, b, c2, d).is_some();
    let edges: Vec<(P2, P2)> = std::iter::once(&f.boundary).chain(&f.openings).flat_map(|r| geom::ring_edges(r)).collect();
    let mut taken: Vec<(P2, P2)> = Vec::new();
    for (a, b) in lines {
        let (a, b) = (snap(a), snap(b));
        if a.dist(b) <= TOL {
            continue;
        }
        let same = |x: &(P2, P2)| (x.0.dist(a) <= TOL && x.1.dist(b) <= TOL) || (x.0.dist(b) <= TOL && x.1.dist(a) <= TOL);
        if taken.iter().any(same) || taken.iter().chain(&edges).any(|(x, y)| cross(a, b, *x, *y)) {
            continue;
        }
        taken.push((a, b));
    }
    f.shape.lines.retain(|l| !taken.iter().any(|(a, b)| cross(l.a, l.b, *a, *b)));
    let known: Vec<P2> = f.shape.points.iter().map(|x| x.at).chain(f.boundary.iter().chain(f.openings.iter().flatten()).copied()).collect();
    let ends = |q: P2| known.iter().any(|x| x.dist(q) <= TOL);
    f.shape.lines.retain(|l| ends(l.a) && ends(l.b));
    for (a, b) in taken {
        let there = f.shape.lines.iter().any(|l| (l.a.dist(a) <= TOL && l.b.dist(b) <= TOL) || (l.a.dist(b) <= TOL && l.b.dist(a) <= TOL));
        if !there && f.shape.lines.len() < MAX_SPLIT_LINES {
            f.shape.lines.push(SplitLine { a, b, ..Default::default() });
        }
    }
    let (faces, top) = super::grade::put(s, id, f);
    Ok(json!({
        "id": id,
        "sloped": true,
        "slope": hundredth(slope),
        "fill": fill,
        "by": by,
        "points": added,
        "moved": moved,
        "lowered": lowered,
        "raised": raised,
        "faces": faces,
        "top": top,
    }))
}
