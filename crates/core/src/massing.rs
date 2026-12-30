//! What an element made from a mass remembers of it, under reserved names in its `params` (as phases and paint are held):
//! a floor `mass_floors` made holds `{mass, level}` under [`FLOOR`], so a second run updates it instead of making another;
//! a wall, floor or roof made by face holds `{mass, face}` under [`FACE`] (an edge number for a wall, `"top"` for a floor or
//! a roof, `{storey, rise}` for a floor of a storey: the `storey`th above the mass's base, `rise` mm apart), so `update_by_face`
//! can rebuild it from the mass as it is now.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::geom::{self, P2};
use crate::model::{Element, Guid, Id, Mass, Model};
use crate::view3d::P3;

mod blend;

pub const FLOOR: &str = "Mass Floor";
pub const FACE: &str = "Mass Face";

/// The face of a mass whose footprint edge lies nearest `p` in plan, within `reach` mm: the mass, and the edge's number
/// from its footprint's first point, as `wall_by_face` takes it. What Pick Faces picks.
pub fn face_at(m: &Model, p: P2, reach: f64) -> Option<(Id, usize)> {
    let mut best: Option<(f64, Id, usize)> = None;
    for (id, e) in m.elements.iter() {
        let Element::Mass(ms) = e else { continue };
        let ring = ms.footprint();
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let d = geom::dist_to_segment(p, *a, b);
            if d <= reach && best.is_none_or(|(was, ..)| d < was) {
                best = Some((d, *id, i));
            }
        }
    }
    best.map(|(_, id, i)| (id, i))
}

/// Whether `name` is one of the parameters a mass's elements hold their mark in: no project or family parameter may take it.
pub fn reserved(name: &str) -> bool {
    matches!(name, FLOOR | FACE)
}

/// The GUID a mark holds under `key` (`mass` or `level`): written as one, or, given by a command, an id.
pub fn mark(o: &serde_json::Map<String, Value>, key: &str) -> Option<Guid> {
    serde_json::from_value(o.get(key)?.clone()).ok()
}

/// The masses and levels the marks in `params` name, each given to `f`, which may put another in its place.
pub fn refs_mut(params: &mut BTreeMap<String, Value>, f: &mut dyn FnMut(&mut Guid)) {
    for key in [FLOOR, FACE] {
        let Some(o) = params.get_mut(key).and_then(Value::as_object_mut) else { continue };
        for k in ["mass", "level"] {
            if let Some(mut g) = mark(o, k) {
                f(&mut g);
                o.insert(k.into(), serde_json::json!(g));
            }
        }
    }
}

/// The masses and levels the marks in `params` name.
pub fn refs(params: &BTreeMap<String, Value>) -> Vec<Guid> {
    [FLOOR, FACE]
        .iter()
        .filter_map(|key| params.get(*key)?.as_object())
        .flat_map(|o| ["mass", "level"].into_iter().filter_map(|k| mark(o, k)))
        .collect()
}

/// What an element's mark says, if `key` is where one is held: a mass of the project, and the level or the face of it.
pub(crate) fn check_value(m: &Model, who: &str, key: &str, v: &Value, e: &Element) -> Option<Result<(), String>> {
    reserved(key).then(|| {
        let shape = if key == FLOOR { "{mass, level}" } else { "{mass, face}" };
        let wrong = || format!("{who}: `{key}` is {shape}, not {v}");
        let o = v.as_object().filter(|o| o.len() == 2).ok_or_else(wrong)?;
        let mass = mark(o, "mass").ok_or_else(wrong)?;
        if !matches!(m.elements.get(mass), Some(Element::Mass(_))) {
            return Err(format!("{who}: `{key}` names {mass}, which isn't a mass"));
        }
        if key == FLOOR {
            if !matches!(e, Element::Floor(_)) {
                return Err(format!("{who}: only a floor holds `{key}`"));
            }
            let level = mark(o, "level").ok_or_else(wrong)?;
            m.level(level).map(|_| ()).ok_or_else(|| format!("{who}: `{key}` names {level}, which isn't a level"))
        } else {
            match (e, o.get("face").and_then(face_value)) {
                (Element::Wall(_), Some(Face::Edge(_))) => Ok(()),
                (Element::Floor(_) | Element::Roof(_), Some(Face::Top)) => Ok(()),
                (Element::Floor(_), Some(Face::Storey { .. })) => Ok(()),
                _ => Err(format!(
                    "{who}: `{key}` is {shape}: a wall's face is an edge number, a floor's or a roof's is \"top\", a storey's floor is {{storey, rise}} with the storey under {MAX_STOREYS} and a rise above 0, not {v}"
                )),
            }
        }
    })
}

/// The most storeys a building's floors are made for.
pub const MAX_STOREYS: usize = 500;

/// The face of a mass an element was made on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    /// A wall on an edge of the footprint, numbered from its first point.
    Edge(usize),
    /// A floor or a roof on the top.
    Top,
    /// A floor of a storey: the footprint at `index` times `rise` mm over the base.
    Storey { index: usize, rise: f64 },
}

/// The face a mark's `face` value names, if it is one.
fn face_value(v: &Value) -> Option<Face> {
    if let Some(n) = v.as_u64() {
        return usize::try_from(n).ok().map(Face::Edge);
    }
    if v == "top" {
        return Some(Face::Top);
    }
    let o = v.as_object().filter(|o| o.len() == 2)?;
    let index = usize::try_from(o.get("storey")?.as_u64()?).ok().filter(|i| *i < MAX_STOREYS)?;
    let rise = o.get("rise")?.as_f64().filter(|r| r.is_finite() && *r > 0.0 && *r <= crate::model::MAX_COORD)?;
    Some(Face::Storey { index, rise })
}

/// The mass and the face a by-face element was made on, if it holds a mark.
pub fn face_of(e: &Element) -> Option<(Guid, Face)> {
    let o = e.params()?.get(FACE)?.as_object()?;
    Some((mark(o, "mass")?, face_value(o.get("face")?)?))
}

/// The floors `mass_floors` made from `mass` that still lie on the level their mark names, with that level.
pub fn floors_of(m: &Model, mass: Guid) -> Vec<(Id, Guid)> {
    m.elements
        .iter()
        .filter_map(|(id, e)| {
            let Element::Floor(f) = e else { return None };
            let o = f.params.get(FLOOR)?.as_object()?;
            (mark(o, "mass")? == mass && mark(o, "level")? == f.level).then_some((*id, f.level))
        })
        .collect()
}

/// `params` without a mass's marks: a copy or a split piece is an ordinary element.
pub fn detach(params: &mut BTreeMap<String, Value>) {
    params.remove(FLOOR);
    params.remove(FACE);
}

/// The marks that name a mass in `gone` taken off, since it's deleted: what was made from it is ordinary from then on.
pub fn forget(m: &mut Model, gone: &BTreeSet<Guid>) {
    let lookup = m.lookup();
    let candidates: BTreeSet<Id> = gone.iter().flat_map(|g| lookup.referrers(g)).collect();
    let affected: Vec<Id> = candidates
        .into_iter()
        .filter(|id| {
            m.elements.get(*id).and_then(Element::params).is_some_and(|params| {
                [FLOOR, FACE].iter().any(|key| {
                    params.get(*key).and_then(Value::as_object).and_then(|o| mark(o, "mass")).is_some_and(|mass| gone.contains(&mass))
                })
            })
        })
        .collect();
    for id in affected {
        if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
            for key in [FLOOR, FACE] {
                if params.get(key).and_then(Value::as_object).and_then(|o| mark(o, "mass")).is_some_and(|mass| gone.contains(&mass)) {
                    params.remove(key);
                }
            }
        }
    }
}

/// Original whole-model cleanup, retained as the deletion oracle.
#[cfg(test)]
pub(crate) fn forget_from_scratch(m: &mut Model, gone: &BTreeSet<Guid>) {
    for params in m.elements.values_mut().filter_map(Element::params_mut) {
        for key in [FLOOR, FACE] {
            if params.get(key).and_then(Value::as_object).and_then(|o| mark(o, "mass")).is_some_and(|mass| gone.contains(&mass)) {
                params.remove(key);
            }
        }
    }
}

/// Element `e`, made on `face` of `ms` (an edge number for a wall, none for the top), rebuilt from the mass as it is now:
/// a wall stands on the edge as tall as the mass, a floor or a roof lies on its top face. What was done to it since
/// (its type, a roof's slope) stays. The reason, when the face is gone.
pub fn follow(e: &mut Element, ms: &Mass, mass: Id, face: Face) -> Result<(), String> {
    let ring = ms.footprint();
    match (e, face) {
        (Element::Wall(w), Face::Edge(f)) => {
            let n = ring.len();
            let (Some(&a), Some(&b)) = (ring.get(f), ring.get((f + 1) % n)) else {
                return Err(format!("was made on face {f} of mass {mass}, which has {n} faces now (0 to {})", n.saturating_sub(1)));
            };
            if !plumb(&ring, &ms.top_ring(), f) {
                return Err(format!("was made on face {f} of mass {mass}, which leans now: a wall stands plumb"));
            }
            // Counter-clockwise, the mass is to the left of its edge; a wall faces out to its left, so it runs the other way.
            (w.start, w.end, w.level, w.base_offset) = (b, a, ms.level, ms.base_offset);
            w.top_level = ms.top_level;
            if ms.top_level.is_none() {
                w.height = ms.height;
            }
            Ok(())
        }
        (Element::Floor(fl), Face::Top) => {
            (fl.boundary, (fl.level, fl.offset)) = (ms.top_ring(), ms.top_face());
            Ok(())
        }
        (Element::Floor(fl), Face::Storey { index, rise }) => {
            (fl.boundary, fl.level, fl.offset) = (ring, ms.level, ms.base_offset + index as f64 * rise);
            Ok(())
        }
        (Element::Roof(r), Face::Top) => {
            let boundary = crate::commands::roof_eaves(&ms.top_ring(), r.overhang).ok_or_else(|| {
                format!("cannot follow mass {mass}: its top face is too small for an overhang of {} mm; make it less", r.overhang)
            })?;
            (r.boundary, (r.level, r.offset)) = (boundary, ms.top_face());
            Ok(())
        }
        (e, _) => Err(format!("is a {}, which holds no such face of mass {mass}", e.category())),
    }
}

/// Whether roof `r`, on a mirrored mass, is listed the other way round, as the mass now is: a folded one, which stays where it
/// stands, and by which Update to Face can tell a mirror image from a turn. On a rectangle the two give the same corners. One with
/// anything that goes by the number of an edge isn't: it would be on another.
fn turns_with_mass(r: &crate::model::Roof) -> bool {
    !r.shape.is_empty()
        && r.slopes.is_empty()
        && r.plate_offsets.is_empty()
        && r.gables.is_empty()
        && r.fascias.is_empty()
        && r.gutters.is_empty()
        && r.framing_edits.is_empty()
        && r.surface_patterns.is_empty()
}

/// What names an edge of roof `roof` by its number, its outline of `n` corners now listed the other way round, on that same edge:
/// a soffit's lines locked to it and a dormer cut's edges.
fn roof_reversed(m: &mut Model, roof: Id, n: usize, lookup: &crate::derived::Lookup) {
    let Some(guid) = m.elements.guid(roof) else { return };
    // A courtyard's edges, numbered after the outline's, keep theirs.
    let turn = |k: &mut usize| {
        if *k < n {
            *k = (2 * n - 2 - *k) % n;
        }
    };
    for id in lookup.referrers(&guid) {
        // Asked before it is taken to change: what isn't changed stays shared with the model before.
        let on = match m.elements.get(id) {
            Some(Element::Soffit(so)) => so.locks.iter().any(|k| k.host == guid && k.edge.is_some()),
            Some(Element::DormerCut(c)) => c.roof == guid && !c.edges.is_empty(),
            _ => false,
        };
        if !on {
            continue;
        }
        match m.elements.get_mut(id) {
            Some(Element::Soffit(so)) => so.locks.iter_mut().filter(|k| k.host == guid).filter_map(|k| k.edge.as_mut()).for_each(turn),
            Some(Element::DormerCut(c)) => c.edges.iter_mut().for_each(|e| turn(&mut e.edge)),
            _ => {}
        }
    }
}

/// Renumber the walls of a mirrored mass to follow their original edges. Reversing the ring moves edge f to n - 2 - f
/// (mod n), or n - 1 - f for a blend whose first corner stays at the start.
pub fn mirrored(m: &mut Model, mass: Id) {
    let lookup = m.lookup();
    mirrored_with_lookup(m, mass, &lookup);
}

// A relocation already has the referrers of every mass it moves. Renumbering edges keeps those links.
pub(crate) fn mirrored_with_lookup(m: &mut Model, mass: Id, lookup: &crate::derived::Lookup) {
    let (Some(Element::Mass(ms)), Some(guid)) = (m.elements.get(mass), m.elements.guid(mass)) else { return };
    let n = ms.boundary.len();
    let offset = if ms.top.as_ref().is_some_and(|t| t.len() != n) { 1 } else { 2 };
    for id in lookup.referrers(&guid) {
        let Some((owner, on)) = m.elements.get(id).and_then(face_of) else { continue };
        if owner != guid {
            continue;
        }
        let Face::Edge(face) = on else {
            // Asked first, as in `roof_reversed`.
            if on == Face::Top
                && matches!(m.elements.get(id), Some(Element::Roof(r)) if turns_with_mass(r))
                && let Some(Element::Roof(r)) = m.elements.get_mut(id)
            {
                r.boundary.reverse();
                let n = r.boundary.len();
                roof_reversed(m, id, n, lookup);
            }
            continue;
        };
        if face >= n {
            continue;
        }
        let mirrored = (2 * n - offset - face) % n;
        if mirrored != face
            && let Some(mark) =
                m.elements.get_mut(id).and_then(Element::params_mut).and_then(|p| p.get_mut(FACE)).and_then(Value::as_object_mut)
        {
            mark.insert("face".into(), Value::from(mirrored));
        }
    }
}

/// A section a fraction `t` of the way up. At the ends of a blend return just the original corners, so a floor or
/// a snap on a cap sees the outline as drawn.
pub fn ring_at(bottom: &[P2], top: &[P2], t: f64) -> Vec<P2> {
    if bottom.len() != top.len() {
        if t == 0.0 {
            return bottom.to_vec();
        }
        if t == 1.0 {
            return top.to_vec();
        }
        if let Some((a, b)) = blend::pair(bottom, top) {
            return interpolate(&a.points, &b.points, t);
        }
    }
    interpolate(bottom, top, t)
}

fn interpolate(bottom: &[P2], top: &[P2], t: f64) -> Vec<P2> {
    bottom.iter().zip(top).map(|(a, b)| *a + (*b - *a) * t).collect()
}

/// Whether face `f` of a mass stands plumb over the whole original footprint edge.
pub fn plumb(bottom: &[P2], top: &[P2], f: usize) -> bool {
    if f >= bottom.len() {
        return false;
    }
    if bottom.len() != top.len() {
        return plumb_faces(bottom, top)[f];
    }
    plumb_edge(bottom, top, f)
}

fn plumb_edge(bottom: &[P2], top: &[P2], f: usize) -> bool {
    [f, (f + 1) % bottom.len()].iter().all(|&i| bottom[i].dist(top[i]) <= 1e-6)
}

/// Test all edges against a single pairing. A corner inside an edge can lean even when both ends stand plumb.
pub(crate) fn plumb_faces(bottom: &[P2], top: &[P2]) -> Vec<bool> {
    if let Some((a, b)) = blend::pair(bottom, top) {
        let n = a.points.len();
        return a.corners.windows(2).map(|edge| (edge[0]..=edge[1]).all(|i| a.points[i % n].dist(b.points[i % n]) <= 1e-6)).collect();
    }
    (0..bottom.len()).map(|i| top.len() == bottom.len() && plumb_edge(bottom, top, i)).collect()
}

/// How many strips up its height a side that isn't flat is cut into. A side is flat when its twin edges are parallel (a sheared
/// or a tapered mass), and two triangles are it; one that twists is a curved patch, and each strip of two triangles lies a little
/// inside it. shortcut: the error shrinks as 1/strips (under 2% of the volume for a 45° turn); raise it if a loft needs finer.
const STRIPS: usize = 16;

/// The outward skin of a lofted mass from its counter-clockwise outlines. A blend uses the same seams on the caps
/// and sides, and the same number of strips on adjacent sides so every triangle edge has a mate.
pub fn tris(bottom: &[P2], top: &[P2], z: (f64, f64)) -> Vec<[P3; 3]> {
    let at = |p: P2, z: f64| [p.0, p.1, z];
    let mut out = Vec::new();
    let pair = blend::pair(bottom, top);
    let (bottom, top) = if let Some((a, b)) = &pair {
        b.cap(top, |t| out.push(t.map(|p| at(p, z.1))));
        a.cap(bottom, |[a, b, c]| out.push([a, c, b].map(|p| at(p, z.0))));
        (a.points.as_slice(), b.points.as_slice())
    } else {
        for t in geom::triangulate(top) {
            out.push(t.map(|i| at(top[i], z.1)));
        }
        for [a, b, c] in geom::triangulate(bottom) {
            out.push([a, c, b].map(|i| at(bottom[i], z.0)));
        }
        (bottom, top)
    };
    let n = bottom.len().min(top.len());
    let strips = (20_000 / n.max(1)).clamp(1, STRIPS);
    let flat = |i: usize| {
        let (u, v) = (bottom[(i + 1) % n] - bottom[i], top[(i + 1) % n] - top[i]);
        u.cross(v).abs() <= 1e-9 * u.length() * v.length() + 1e-9
    };
    let split_all = pair.is_some() && (0..n).any(|i| !flat(i));
    for i in 0..n {
        let ((b0, b1), (t0, t1)) = ((bottom[i], bottom[(i + 1) % n]), (top[i], top[(i + 1) % n]));
        let k = if split_all || !flat(i) { strips } else { 1 };
        // Use the exact top vertices on the last strip of a blend, including for non-integral coordinates.
        let at = |f: f64| {
            if pair.is_some() && f == 0.0 {
                ((b0, b1), z.0)
            } else if pair.is_some() && f == 1.0 {
                ((t0, t1), z.1)
            } else {
                ((b0 + (t0 - b0) * f, b1 + (t1 - b1) * f), z.0 + (z.1 - z.0) * f)
            }
        };
        for j in 0..k {
            let (((l0, l1), zl), ((h0, h1), zh)) = (at(j as f64 / k as f64), at((j + 1) as f64 / k as f64));
            out.push([[l0.0, l0.1, zl], [l1.0, l1.1, zl], [h1.0, h1.1, zh]]);
            out.push([[l0.0, l0.1, zl], [h1.0, h1.1, zh], [h0.0, h0.1, zh]]);
        }
    }
    out
}

/// Where the upright plane through `p` along unit `u` cuts a skin of triangles, as lines of `(s, z)` points: `s` along the
/// plane from `p`, kept between 0 and `len`, and each line as long as its pieces join end to end.
pub fn section_lines(skin: &[[P3; 3]], p: P2, u: P2, len: f64) -> Vec<Vec<P2>> {
    let side = |q: &P3| u.cross(P2(q[0], q[1]) - p);
    let along = |q: P3| P2(u.dot(P2(q[0], q[1]) - p), q[2]);
    let mut pieces: Vec<(P2, P2)> = Vec::new();
    for t in skin {
        let d = t.each_ref().map(side);
        let mut hits = Vec::new();
        for k in 0..3 {
            let (a, b, da, db) = (t[k], t[(k + 1) % 3], d[k], d[(k + 1) % 3]);
            if (da < 0.0) != (db < 0.0) {
                // The same point whichever triangle reaches it, so pieces meet exactly.
                let ((a, da), (b, db)) = if a <= b { ((a, da), (b, db)) } else { ((b, db), (a, da)) };
                let f = da / (da - db);
                hits.push(along([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]));
            }
        }
        if let [x, y] = hits[..]
            && x.dist(y) > 1e-9
            && x.0.max(y.0) >= 0.0
            && x.0.min(y.0) <= len
        {
            // Only what lies between 0 and `len` along the plane.
            let cut = |from: P2, to: P2, edge: f64| from + (to - from) * ((edge - from.0) / (to.0 - from.0));
            let clip = |a: P2, b: P2| {
                let a = if a.0 < 0.0 {
                    cut(a, b, 0.0)
                } else if a.0 > len {
                    cut(a, b, len)
                } else {
                    a
                };
                let b = if b.0 < 0.0 {
                    cut(b, a, 0.0)
                } else if b.0 > len {
                    cut(b, a, len)
                } else {
                    b
                };
                (a, b)
            };
            pieces.push(clip(x, y));
        }
    }
    let mut lines: Vec<Vec<P2>> = Vec::new();
    while let Some((a, b)) = pieces.pop() {
        let mut line = vec![a, b];
        // From one end, then from the other.
        for _ in 0..2 {
            while let Some(end) = line.last().copied()
                && let Some(i) = pieces.iter().position(|(c, d)| c.dist(end) < 1e-6 || d.dist(end) < 1e-6)
            {
                let (c, d) = pieces.swap_remove(i);
                line.push(if c.dist(end) < 1e-6 { d } else { c });
            }
            line.reverse();
        }
        lines.push(line);
    }
    lines
}

/// Both outlines must run the same way round and the section must keep its area all the way up.
pub fn loft_problem(bottom: &[P2], top: &[P2]) -> Option<String> {
    let base = geom::area(bottom);
    let crown = geom::area(top);
    if crown * base <= 0.0 {
        return Some("its top outline runs the other way round from its footprint".into());
    }
    if bottom.len() != top.len() {
        // Use the same first corners as Mass::footprint and Mass::top_ring, also on a clockwise edit.
        let reversed;
        let (bottom, top) = if base < 0.0 {
            let reverse = |r: &[P2]| r.iter().rev().copied().collect::<Vec<_>>();
            reversed = (reverse(bottom), reverse(top));
            (reversed.0.as_slice(), reversed.1.as_slice())
        } else {
            (bottom, top)
        };
        let (base, crown) = (base.abs(), crown.abs());
        if geom::ring_edges(bottom).chain(geom::ring_edges(top)).any(|(a, b)| a.dist(b) < 1e-6) {
            return Some("its blended outlines need distinct consecutive points".into());
        }
        let (a, b) = blend::pair(bottom, top)?;
        if a.points.len() > crate::model::MAX_POINTS {
            return Some(format!("its blended outline has more than {} points", crate::model::MAX_POINTS));
        }
        // Area is quadratic because the paired corners move linearly. Check its interior minimum directly,
        // including a collapse between two sixteenths.
        let area = |t| geom::area(&interpolate(&a.points, &b.points, t));
        let quadratic = 2.0 * (base + crown - 2.0 * area(0.5));
        if quadratic > 0.0 {
            let t = 0.5 + (base - crown) / (2.0 * quadratic);
            if t > 0.0 && t < 1.0 && area(t) <= crate::model::TOL * crate::model::TOL {
                return Some(format!("lofted between its outlines it collapses {:.2}% of the way up", t * 100.0));
            }
        }
        return blend::crosses(&a.points, &b.points)
            .then(|| "the blended outline crosses itself. Check the starting corners of both outlines".into());
    }
    // Preserve the existing checks for explicit pairs.
    (1..16).find_map(|k| {
        let ring = ring_at(bottom, top, f64::from(k) / 16.0);
        (geom::area(&ring) * base <= crate::model::TOL * crate::model::TOL)
            .then(|| format!("lofted between its outlines it collapses {k}/16 of the way up"))
    })
}
