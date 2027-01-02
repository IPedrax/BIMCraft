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
use crate::site::sloped::{self, Lay, Pad};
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

/// How many flat slices a leaning column digs with.
const SLICES: usize = 24;

/// Leaning column `e` as flat slices, each what it covers at the slice's middle.
fn leaning(m: &Model, e: &Element) -> Vec<Prism> {
    let Some((low, high)) = m.member_heights(e).filter(|(low, high)| high > low) else { return Vec::new() };
    let step = (high - low) / SLICES as f64;
    let slice = |k: usize| {
        let z = low + step * k as f64;
        m.member_cut_at(e, z + step / 2.0, 0.0)
            .into_iter()
            .filter(|ring| ring.len() >= 3)
            .map(move |ring| (ring, Plane::flat(z), Plane::flat(z + step)))
    };
    (0..SLICES).flat_map(slice).collect()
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
            if m.is_shaped(e) {
                return leaning(m, e);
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
    for piece in topo::top(m, t).iter() {
        let on_own = |q: P2| geom::ring_edges(&piece.0).any(|(a, b)| geom::dist_to_segment(q, a, b) <= 0.01);
        for open in opened(piece, &cutters) {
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

/// The most corners the outlines of a sloped excavation have, all together.
const MAX_CORNERS: usize = 400;

/// What element `id` digs a sloped excavation with: outlines in plan, each with the plane of the underside over it. A
/// floor's, a roof's and a toposolid's own outline and a wall's all round, where one plane is under all of it; else each
/// piece of its underside, the sides of all of them together the lowest there.
fn undersides(m: &Model, id: Id) -> Vec<(Vec<P2>, Plane)> {
    let pieces: Vec<(Vec<P2>, Plane)> = prisms(m, id).into_iter().map(|(ring, low, _)| (ring, low)).collect();
    let Some((_, first)) = pieces.first().cloned() else { return Vec::new() };
    let one = pieces.iter().all(|(ring, low)| ring.iter().all(|q| (first.at(*q) - low.at(*q)).abs() <= TOUCH));
    let whole = match m.elements.get(id) {
        Some(Element::Floor(f)) => f.boundary.clone(),
        Some(Element::Roof(r)) => r.boundary.clone(),
        Some(Element::Toposolid(t)) => t.boundary.clone(),
        Some(Element::Wall(_)) => crate::walls::outline(m, id),
        _ => Vec::new(),
    };
    if one && whole.len() >= 3 { vec![(whole, first)] } else { pieces }
}

/// The sloped excavation: the top of toposolid `id` reshaped to the elements of `by`, its sides at `slope` percent
/// ([`crate::site::sloped`]).
fn sloped(s: &mut Session, c: &str, id: Id, by: &[Id], slope: f64, fill: bool) -> Result<Value, String> {
    if !(slope.is_finite() && (1.0..=1000.0).contains(&slope)) {
        return Err(bad(c, format!("`slope` is percent, 1 to 1000 (100 is 1 up for 1 along), not {slope}")));
    }
    let m = &s.model;
    let mut f = m.shapeable(id).map_err(|e| bad(c, format!("{id}: {e}")))?;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    let at = |p: P2| format!("({:.0}, {:.0})", p.0, p.1);
    // The ground as it lies.
    let lay = Lay::new(topo::whole_top(m, t));
    let edges: Vec<(P2, P2)> = std::iter::once(&f.boundary).chain(&f.openings).flat_map(|r| geom::ring_edges(r)).collect();
    let on_edge = |ring: &[P2], q: P2| sloped::off(ring, q) <= TOL;
    let on_ground = |q: P2| {
        (geom::contains(&f.boundary, q) || on_edge(&f.boundary, q)) && !f.openings.iter().any(|o| geom::contains(o, q) && !on_edge(o, q))
    };
    let mut pads: Vec<Pad> = Vec::new();
    for cutter in by {
        let outlines = undersides(m, *cutter);
        if outlines.is_empty() {
            return Err(bad(c, format!("{cutter} has no outline to slope the ground from")));
        }
        if let Some(q) = outlines.iter().flat_map(|(ring, _)| ring).find(|q| !on_ground(**q)) {
            return Err(bad(
                c,
                format!(
                    "{cutter} stands off the toposolid at {}: a sloped excavation needs the whole of it over the ground; move it, \
                     or leave `slope` out for a vertical cut",
                    at(*q)
                ),
            ));
        }
        let corners = pads.iter().map(|p| p.ring.len()).sum::<usize>() + outlines.iter().map(|(ring, _)| ring.len()).sum::<usize>();
        if corners > MAX_CORNERS {
            return Err(bad(c, format!("the outlines to slope from have {corners} corners, more than {MAX_CORNERS}")));
        }
        for (ring, under) in outlines {
            pads.push(Pad::new(&ring, under, slope / 100.0, fill, lay.around()).map_err(|e| bad(c, format!("{cutter}: {e}")))?);
        }
    }
    // Round the outlines: how many of their corners the ground comes down at, and up.
    let (mut lowered, mut raised) = (0usize, 0usize);
    for q in pads.iter().flat_map(|p| &p.ring) {
        let Some(lies) = lay.at(*q) else { continue };
        let z = sloped::graded(&pads, fill, *q, lies);
        lowered += usize::from(z < lies - 0.5);
        raised += usize::from(z > lies + 0.5);
    }
    let corners: Vec<P2> = edges.iter().map(|e| e.0).collect();
    let own: Vec<P2> = f.shape.points.iter().map(|x| x.at).chain(corners.iter().copied()).collect();
    // The ground's own points and its corners where the grading passes over them take its height there.
    let reset: Vec<(P2, f64)> = own
        .iter()
        .filter_map(|q| {
            let lies = lay.at(*q)?;
            let z = sloped::graded(&pads, fill, *q, lies);
            ((z - lies).abs() > 0.5).then_some((*q, z))
        })
        .collect();
    let folds = sloped::folds(&pads, fill, &lay, &edges, &own);
    // A side runs only so far.
    let made = folds.lines.iter().take(folds.own).filter_map(|(i, _)| folds.points.get(*i));
    let from = |q: P2| pads.iter().map(|p| if p.over(q) { 0.0 } else { sloped::off(&p.ring, q) }).fold(f64::INFINITY, f64::min);
    if let Some((q, _)) = made.chain(&reset).find(|(q, _)| from(*q) > REACH) {
        return Err(bad(
            c,
            format!(
                "a side at {slope} % does not meet the ground within {} m: at {} it is still on its way; give a steeper `slope`",
                REACH / 1000.0,
                at(*q)
            ),
        ));
    }
    // The ground's own points and corners take their heights, then the new ones are placed; one within 2 mm of a corner a
    // digging has gives way to it.
    let mut placed: Vec<(P2, f64)> = reset.clone();
    placed.extend(folds.points.iter().filter(|(q, _)| !reset.iter().any(|(x, _)| x.dist(*q) <= TOL)));
    f.shape.points.retain(|x| folds.points.iter().all(|(q, _)| q.dist(x.at) > 2.0 || q.dist(x.at) <= TOL));
    let was = f.shape.points.len();
    for (q, z) in &placed {
        super::grade::set(m, &mut f, *q, *z);
    }
    let added = f.shape.points.len().saturating_sub(was);
    // The new fold lines, but along the ground's edges, which are folds as they are.
    let cross = |a: P2, b: P2, c2: P2, d: P2| super::grade::crossing(a, b, c2, d).is_some();
    let along_edge =
        |a: P2, b: P2| edges.iter().any(|(x, y)| [a, b, (a + b) * 0.5].iter().all(|q| geom::dist_to_segment(*q, *x, *y) <= TOL));
    let ends = |l: &(usize, usize)| Some((folds.points.get(l.0)?.0, folds.points.get(l.1)?.0));
    let mut taken: Vec<(P2, P2)> = Vec::new();
    for (i, (a, b)) in folds.lines.iter().enumerate().filter_map(|(i, l)| Some((i, ends(l)?))) {
        // The ground's own folds beside the grading are held only while there is room for them.
        if a.dist(b) <= TOL || along_edge(a, b) || (i >= folds.own && taken.len() + f.shape.lines.len() >= MAX_SPLIT_LINES) {
            continue;
        }
        if !taken.iter().chain(&edges).any(|(x, y)| cross(a, b, *x, *y)) {
            taken.push((a, b));
        }
    }
    // A fold of the ground a new one crosses is cut there, and what lies on ground left as it was stays.
    let known: Vec<P2> = f.shape.points.iter().map(|x| x.at).chain(corners).collect();
    let is_known = |q: P2| known.iter().any(|x| x.dist(q) <= TOL);
    let mut kept: Vec<SplitLine> = Vec::new();
    for l in std::mem::take(&mut f.shape.lines) {
        if !(is_known(l.a) && is_known(l.b)) {
            continue;
        }
        if !taken.iter().any(|(a, b)| cross(l.a, l.b, *a, *b)) {
            kept.push(l);
            continue;
        }
        let mut stops: Vec<(f64, P2)> = known
            .iter()
            .filter(|q| geom::dist_to_segment(**q, l.a, l.b) <= TOL)
            .map(|q| (geom::param_on_segment(*q, l.a, l.b), *q))
            .collect();
        stops.sort_by(|x, y| x.0.total_cmp(&y.0));
        for pair in stops.windows(2) {
            let (a, b) = (pair[0].1, pair[1].1);
            if a.dist(b) > TOL && !taken.iter().any(|(x, y)| cross(a, b, *x, *y)) {
                kept.push(SplitLine { a, b, ..Default::default() });
            }
        }
    }
    let same = |l: &SplitLine, a: P2, b: P2| (l.a.dist(a) <= TOL && l.b.dist(b) <= TOL) || (l.a.dist(b) <= TOL && l.b.dist(a) <= TOL);
    for (a, b) in taken {
        if !kept.iter().any(|l| same(l, a, b)) {
            kept.push(SplitLine { a, b, ..Default::default() });
        }
    }
    f.shape.lines = kept;
    let (faces, top) = super::grade::put(s, id, f);
    Ok(json!({
        "id": id,
        "sloped": true,
        "slope": hundredth(slope),
        "fill": fill,
        "by": by,
        "points": added,
        "moved": reset.len(),
        "lowered": lowered,
        "raised": raised,
        "faces": faces,
        "top": top,
    }))
}
