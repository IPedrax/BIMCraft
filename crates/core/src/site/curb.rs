//! Curbs (kerbs): elements of their own category, each a run whose section is a curb's
//! ([the site](../../../../docs/areas/site.md#curbs)). Drawn free as a beam is, or placed along the edges of a host's
//! outline (a floor's, a hardscape's, a toposolid's): outside the edge and against it, its top the host's top there
//! raised by its type's Vertical Offset, in as many pieces as the top has slopes along the edge.

use serde_json::{Value, json};

use crate::commands::{absent, bad, chain, element_id, flag, only, type_param};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Justify, Model, Run, TOL};
use crate::walls::Plane;

/// The most edges of one outline curbs are placed along at once, and the most pieces one edge's curb is in.
const MAX_EDGES: usize = 2_000;
const MAX_PIECES: usize = 200;

/// A host's outline, counter-clockwise, the level it is on, and its top in pieces.
struct Host {
    ring: Vec<P2>,
    level: crate::ids::Guid,
    top: Vec<(Vec<P2>, Plane)>,
}

fn host(c: &str, m: &Model, id: Id) -> Result<Host, String> {
    let (ring, level, top) = match m.elements.get(id) {
        Some(Element::Floor(f)) => (f.boundary.clone(), f.level, m.floor_faces(f)),
        Some(Element::Toposolid(t)) => (t.boundary.clone(), t.level, crate::site::topo::top(m, t)),
        Some(e) => {
            return Err(bad(c, format!("{id} is a {}: curbs stand along a floor's, a hardscape's or a toposolid's outline", e.category())));
        }
        None => return Err(bad(c, format!("no element {id}"))),
    };
    let ring = if geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring };
    if ring.len() < 3 {
        return Err(bad(c, format!("{id} has no outline to put curbs along")));
    }
    Ok(Host { ring, level, top })
}

impl Host {
    /// How high its top is at `q`, a point of its outline: of the piece `q` is in or on, the highest where pieces meet.
    fn height(&self, q: P2) -> Option<f64> {
        let near = |ring: &[P2]| geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        self.top
            .iter()
            .filter(|(ring, _)| near(ring))
            .map(|(_, plane)| plane.at(q))
            .fold(None, |best: Option<f64>, z| Some(best.map_or(z, |b| b.max(z))))
    }

    /// Where along edge a–b (0 to 1) its top may change slope: where the edge meets an edge of a piece of the top.
    fn breaks(&self, a: P2, b: P2) -> Vec<f64> {
        let along = b - a;
        let len2 = along.dot(along);
        let mut out = vec![0.0, 1.0];
        if len2 <= 0.0 {
            return out;
        }
        for (ring, _) in &self.top {
            for q in ring {
                let t = (*q - a).dot(along) / len2;
                if t > 0.0 && t < 1.0 && q.dist(a + along * t) <= TOL {
                    out.push(t);
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|x, y| (*x - *y).abs() * len2.sqrt() <= 1.0);
        out
    }
}

/// The curbs of `m` that lie along edge a–b of an outline, on its outer side or on it: both ends within their width
/// of the edge.
fn along(m: &Model, a: P2, b: P2) -> Vec<Id> {
    let way = b - a;
    let len = way.0.hypot(way.1);
    if len <= TOL {
        return Vec::new();
    }
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Curb(r) => {
                let width = m.types.runs.get("curb").and_then(|t| t.get(&r.type_name)).map_or(0.0, |t| t.width);
                let near = |q: P2| geom::dist_to_segment(q, a, b) <= width + 1.0;
                let parallel = ((r.end - r.start).cross(way) / len).abs() <= 1.0 + r.start.dist(r.end) * 1e-3;
                (near(r.start) && near(r.end) && parallel).then_some(*id)
            }
            _ => None,
        })
        .collect()
}

/// The `curb` command.
pub fn curb(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "curb";
    if absent(p.get("host")) {
        return chain(s, p, "curb");
    }
    only(c, p, &["host", "edges", "remove", "type"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("host").unwrap_or(&Value::Null))?;
    let h = host(c, m, id)?;
    let n = h.ring.len();
    let remove = flag(c, p, "remove")?;
    let edges: Option<Vec<usize>> = match p.get("edges") {
        v if absent(v) => None,
        Some(Value::Array(a)) if !a.is_empty() && a.len() <= MAX_EDGES => {
            let mut out = Vec::new();
            for v in a {
                match v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i < n) {
                    Some(i) if !out.contains(&i) => out.push(i),
                    Some(_) => {}
                    None => {
                        return Err(bad(c, format!("`edges` are edges of the outline, counted from 0: {id}'s has {n}, and {v} is none")));
                    }
                }
            }
            Some(out)
        }
        Some(_) => return Err(bad(c, format!("`edges` is a list of 1 to {MAX_EDGES} edges of the outline, counted from 0"))),
        None => None,
    };
    let edge = |i: usize| (h.ring[i % n], h.ring[(i + 1) % n]);
    if remove {
        if !absent(p.get("type")) {
            return Err(bad(c, "`remove` takes curbs away: it takes no `type`"));
        }
        let mut gone: Vec<Id> = Vec::new();
        for i in edges.clone().unwrap_or_else(|| (0..n).collect()) {
            let (a, b) = edge(i);
            for x in along(m, a, b) {
                if !gone.contains(&x) {
                    gone.push(x);
                }
            }
        }
        if gone.is_empty() {
            return Err(bad(c, format!("no curb lies along {} of {id}", if edges.is_some() { "those edges" } else { "the outline" })));
        }
        crate::commands::delete_ids(s, &gone)?;
        return Ok(json!({"host": id, "removed": gone, "ids": [], "edges": edges.unwrap_or_default()}));
    }
    let type_name = type_param(c, p, m, "curb")?;
    let Some(t) = m.types.runs.get("curb").and_then(|x| x.get(&type_name)) else {
        return Err(bad(c, format!("no curb type `{type_name}`")));
    };
    let (half, lift) = (t.width / 2.0, t.lift);
    // The edges to put curbs along: those asked for, less the ones that have one; all that have none when none is asked for.
    let has = |i: usize| {
        let (a, b) = edge(i);
        !along(m, a, b).is_empty()
    };
    let wanted: Vec<usize> = match &edges {
        Some(list) => {
            if let Some(i) = list.iter().find(|i| has(**i)) {
                return Err(bad(c, format!("edge {i} of {id} has a curb already: `remove` it first, or leave the edge out")));
            }
            list.clone()
        }
        None => (0..n).filter(|i| !has(*i)).collect(),
    };
    if wanted.is_empty() {
        return Err(bad(c, format!("every edge of {id} has a curb already")));
    }
    // Whether edge `i` has or gets a curb: its neighbour's curb then meets it in a mitre at the corner between them.
    let curbed = |i: usize| wanted.contains(&(i % n)) || has(i % n);
    let out_of = |a: P2, b: P2| {
        let e = b - a;
        let len = e.0.hypot(e.1);
        if len > 0.0 { P2(e.1 / len, -e.0 / len) } else { P2(0.0, 0.0) }
    };
    let base = m.elevation(h.level);
    let mut made: Vec<Element> = Vec::new();
    for &i in &wanted {
        let (a, b) = edge(i);
        if a.dist(b) <= TOL {
            continue;
        }
        let out = out_of(a, b);
        // Its line: the edge moved out by half its width; at a corner shared with another curbed edge, as far as the
        // two lines' meeting, else square at the corner.
        let corner = |at: P2, other: P2, there: bool| -> P2 {
            let plain = at + out * half;
            if !there {
                return plain;
            }
            let both = out + other;
            let k = 1.0 + out.dot(other);
            // Turning back on itself there is no meeting to reach.
            if k < 0.2 { plain } else { at + both * (half / k) }
        };
        let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
        let start = corner(a, out_of(edge(prev).0, edge(prev).1), curbed(prev));
        let end = corner(b, out_of(edge(next).0, edge(next).1), curbed(next));
        let breaks = h.breaks(a, b);
        if breaks.len() > MAX_PIECES {
            return Err(bad(
                c,
                format!("the top of {id} has {} slopes along edge {i}: more than {MAX_PIECES} pieces of curb", breaks.len() - 1),
            ));
        }
        // The top's height at each break, the curb's line from its start to its end over the same breaks.
        let mut stations: Vec<(P2, f64)> = Vec::new();
        for (k, t) in breaks.iter().enumerate() {
            let on = a + (b - a) * *t;
            let Some(z) = h.height(on) else { continue };
            let at = if k == 0 {
                start
            } else if k + 1 == breaks.len() {
                end
            } else {
                on + out * half
            };
            stations.push((at, z - base + lift));
        }
        // Stations the curb runs straight through are no breaks of it.
        let mut k = 1;
        while k + 1 < stations.len() {
            let ((p0, z0), (p1, z1), (p2, z2)) = (stations[k - 1], stations[k], stations[k + 1]);
            let whole = p0.dist(p2);
            let straight = whole > TOL && (z1 - (z0 + (z2 - z0) * p0.dist(p1) / whole)).abs() <= 0.5;
            if straight {
                stations.remove(k);
            } else {
                k += 1;
            }
        }
        for pair in stations.windows(2) {
            let ((start, z0), (end, z1)) = (pair[0], pair[1]);
            if start.dist(end) <= TOL {
                continue;
            }
            let run = Run {
                size: None,
                roll: 0.0,
                slope_arrow: true,
                follow: None,
                drip: None,
                imported: None,
                type_name: type_name.clone(),
                level: h.level,
                start,
                end,
                offset: z0,
                end_offset: ((z1 - z0).abs() > 0.01).then_some(z1),
                start_extension: 0.0,
                end_extension: 0.0,
                justify: Justify::Top,
                join: true,
                system: String::new(),
                params: Default::default(),
            };
            made.extend(Element::of_run("curb", run));
        }
    }
    if made.is_empty() {
        return Err(bad(c, format!("{id} has no top along those edges to stand curbs at")));
    }
    let m = s.model_mut();
    let ids: Vec<Id> = made.into_iter().map(|e| m.insert(e)).collect();
    Ok(json!({"host": id, "ids": ids, "edges": wanted, "removed": []}))
}

/// The edge of a host's outline nearest `q`, within `reach` of it: the host, the edge as `curb` counts it, and its ends.
/// What a front end picks an edge to curb with. Of hosts as near, a floor or a hardscape comes before a sub-division,
/// and a sub-division before its toposolid: paving's edge lies on the ground's.
pub fn edge_at(m: &Model, q: P2, reach: f64) -> Option<(Id, usize, P2, P2)> {
    if !(q.is_finite() && reach.is_finite()) {
        return None;
    }
    let mut best: Option<(f64, u8, Id, usize, P2, P2)> = None;
    for (id, e) in m.elements.iter() {
        let (ring, rank) = match e {
            Element::Floor(f) => (&f.boundary, 0),
            Element::Toposolid(t) if t.host.is_some() => (&t.boundary, 1),
            Element::Toposolid(t) => (&t.boundary, 2),
            _ => continue,
        };
        let n = ring.len();
        if n < 3 {
            continue;
        }
        // As `curb` counts them: the outline counter-clockwise.
        let turned = geom::area(ring) < 0.0;
        let at = |i: usize| if turned { ring[n - 1 - i % n] } else { ring[i % n] };
        for i in 0..n {
            let (a, b) = (at(i), at(i + 1));
            let d = geom::dist_to_segment(q, a, b);
            if d <= reach && best.is_none_or(|(bd, br, ..)| d < bd - 1.0 || ((d - bd).abs() <= 1.0 && rank < br)) {
                best = Some((d, rank, *id, i, a, b));
            }
        }
    }
    best.map(|(_, _, id, i, a, b)| (id, i, a, b))
}

/// The curbs along edge `edge` of host `id`'s outline, as `curb` counts its edges.
pub fn on_edge(m: &Model, id: Id, edge: usize) -> Vec<Id> {
    let Ok(h) = host("curb", m, id) else { return Vec::new() };
    let n = h.ring.len();
    along(m, h.ring[edge % n], h.ring[(edge + 1) % n])
}
