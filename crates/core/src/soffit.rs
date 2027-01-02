//! Roof soffits (Revit's Roof: Soffit): an element of its own, sketched as a floor is, under a roof's eaves. It has a layered
//! type (`types.soffit`, a floor type's layers and thickness), a level and a Height Offset From Level (its top), and may slope
//! by a slope arrow, or by a sketch line said to define the slope (made into the arrow it stands for).
//!
//! As Revit's Pick Roof Edges and Pick Walls make lines locked to the roof's edge and the wall's face, a straight sketch line
//! that lies along a roof's edge or a wall's face is locked to it (`locks`), and follows it: after each command
//! ([`keep`]) a locked line is moved onto where its host's edge or face is now, and the lines it meets at its ends are
//! lengthened or shortened along themselves to meet it again, so the soffit's outline follows the roof and the walls. A
//! locked line moved off its host on its own (its sketch redrawn) is no longer locked.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::curves::Curve;
use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::model::{Element, Floor, Model, TOL, Wall};
use crate::sketch::SketchLine;
use crate::walls;

/// How far a line's ends may be from a roof's edge or a wall's face and still lie along it, mm.
const ON: f64 = 0.5;

/// The most locks a soffit holds: one for each of its sketch's lines at most.
pub const MAX_LOCKS: usize = crate::model::MAX_POINTS;

/// A soffit: a slab under a roof's eaves, its underside at its level and `offset` mm above it (Revit's Height Offset From Level),
/// sloping `slope` degrees along its slope arrow, open through `openings`, drawn by `sketch`, with its lines locked to the roof
/// edges and wall faces they were picked on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Soffit {
    #[serde(rename = "type")]
    pub type_name: String,
    pub level: Guid,
    pub boundary: Vec<P2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub openings: Vec<Vec<P2>>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slope: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<[P2; 2]>,
    /// The sketch it was drawn or last edited by: its lines, each a part with an id and a GUID of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketch: Vec<SketchLine>,
    /// Its sketch's lines locked to a roof's edge or a wall's face, by their place in `sketch`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<Lock>,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// Sketch line `line` locked to `host`: a roof's footprint edge `edge` (numbered as `gables` numbers them), or a wall's face
/// `face` (`exterior-finish`, `interior-finish`, `exterior-core`, `interior-core`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub line: usize,
    pub host: Guid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
}

/// The wall faces a line may be locked to.
const FACES: [walls::Face; 4] =
    [walls::Face::ExteriorFinish, walls::Face::InteriorFinish, walls::Face::ExteriorCore, walls::Face::InteriorCore];

/// A straight line's two ends, if `l` is one.
fn straight(l: &SketchLine) -> Option<[P2; 2]> {
    match &l.curve {
        Curve::Poly { points, arcs, closed: false } if points.len() == 2 && arcs.iter().all(|a| *a == 0.0) => {
            Some([*points.first()?, *points.last()?])
        }
        _ => None,
    }
}

/// How far `p` is from the line through `a` and `b`.
fn off_line(p: P2, [a, b]: [P2; 2]) -> f64 {
    let d = (b - a).unit();
    (p - a).cross(d).abs()
}

/// Whether segment `l` lies along the line through `c`.
fn lies_on(l: [P2; 2], c: [P2; 2]) -> bool {
    c[0].dist(c[1]) > TOL && off_line(l[0], c) <= ON && off_line(l[1], c) <= ON
}

/// How much of segment `c` segment `l` covers, mm, when it lies on `c`'s line: none when it doesn't, or misses it.
fn overlap(l: [P2; 2], c: [P2; 2]) -> f64 {
    if !lies_on(l, c) {
        return 0.0;
    }
    let len = c[0].dist(c[1]);
    let d = (c[1] - c[0]).unit();
    let (s, t) = ((l[0] - c[0]).dot(d), (l[1] - c[0]).dot(d));
    (s.max(t).min(len) - s.min(t).max(0.0)).max(0.0)
}

/// Whether segment `l` lies along segment `c`: on its line, and over some of it.
fn lies_along(l: [P2; 2], c: [P2; 2]) -> bool {
    overlap(l, c) > ON
}

/// Where the line a lock names is now: the roof's edge, or the wall's face line, as two points along it; none when its host
/// is gone or hasn't it.
fn carrier(m: &Model, lock: &Lock) -> Option<[P2; 2]> {
    let id = m.elements.id(lock.host)?;
    match (m.elements.get(id)?, lock.edge, lock.face.as_deref()) {
        (Element::Roof(r), Some(k), _) => r.edges().nth(k).map(|(a, b)| [a, b]),
        (Element::Wall(w), _, Some(face)) if w.arc == 0.0 => {
            let face = walls::Face::parse(face)?;
            let points = walls::face_line(m, id, face, 0.0)?.points();
            Some([*points.first()?, *points.last()?]).filter(|[a, b]| a.dist(*b) > TOL)
        }
        _ => None,
    }
}

/// The roof edge or wall face sketch line `l` lies along, as two points along it: what it is locked or could be locked to, which
/// the desktop shows dashed when the line is selected, as Revit shows a line's alignment.
/// `hint`, the host it was picked on, goes first where the line still lies along it.
pub fn reference_of(m: &Model, l: &SketchLine, hint: Option<&Lock>) -> Option<[P2; 2]> {
    let lock = lock_line(m, l, 0, hint)?;
    carrier(m, &lock)
}

/// Sketch line `l`, number `line`, locked: to `hint` (the roof edge or wall face it was picked on) while it lies along it, else
/// to what it lies along now ([`host_of`]); none when it lies along nothing.
pub fn lock_line(m: &Model, l: &SketchLine, line: usize, hint: Option<&Lock>) -> Option<Lock> {
    let s = straight(l)?;
    if let Some(k) = hint
        && carrier(m, k).is_some_and(|c| lies_along(s, c))
    {
        return Some(Lock { line, ..k.clone() });
    }
    let (host, edge, face) = host_of(m, s)?;
    Some(Lock { line, host, edge, face })
}

/// Whether sketch line `l` lies along the roof edge or wall face `k` names: what a pick that names its host must.
pub fn lies_along_host(m: &Model, l: &SketchLine, k: &Lock) -> bool {
    straight(l).zip(carrier(m, k)).is_some_and(|(s, c)| lies_along(s, c))
}

/// The roof edge or wall face straight line `l` lies along and covers most of, if one: what Pick Roof Edges or Pick Walls
/// would have locked it to. A roof's edge or a wall's face only in line with it, somewhere else, isn't; between equals, a
/// roof's edge before a wall's face.
fn host_of(m: &Model, l: [P2; 2]) -> Option<(Guid, Option<usize>, Option<String>)> {
    let mut best: Option<(f64, Guid, Option<usize>, Option<String>)> = None;
    let mut consider = |o: f64, g: Option<Guid>, edge: Option<usize>, face: Option<String>| {
        if let Some(g) = g
            && o > ON
            && best.as_ref().is_none_or(|(b, ..)| o > *b + ON)
        {
            best = Some((o, g, edge, face));
        }
    };
    let roofs: Vec<Id> = m.lookup().rare("roof").collect();
    for rid in roofs {
        let Some(Element::Roof(r)) = m.elements.get(rid) else { continue };
        if r.extrusion.is_some() {
            continue;
        }
        for (k, (a, b)) in r.edges().enumerate() {
            consider(overlap(l, [a, b]), m.elements.guid(rid), Some(k), None);
        }
    }
    let lo = P2(l[0].0.min(l[1].0), l[0].1.min(l[1].1));
    let hi = P2(l[0].0.max(l[1].0), l[0].1.max(l[1].1));
    for wid in m.lookup().walls_near([lo.0, lo.1, hi.0, hi.1], 2000.0) {
        let Some(Element::Wall(w)) = m.elements.get(wid) else { continue };
        if w.arc != 0.0 {
            continue;
        }
        for face in faces_of(m, w) {
            let Some(points) = walls::face_line(m, wid, face, 0.0).map(|c| c.points()) else { continue };
            let (Some(a), Some(b)) = (points.first(), points.last()) else { continue };
            consider(overlap(l, [*a, *b]), m.elements.guid(wid), None, Some(face.named().to_string()));
        }
    }
    best.map(|(_, g, edge, face)| (g, edge, face))
}

/// The faces of wall `w` a line may be locked to: its finish faces, and its core's where it has one.
fn faces_of(m: &Model, w: &Wall) -> Vec<walls::Face> {
    let core = walls::core_faces(m, w).is_some();
    FACES.into_iter().filter(|f| !f.is_core() || core).collect()
}

/// The locks of `sketch`'s lines `picked` (made by Pick Roof Edges or Pick Walls, as Revit locks only those): each straight one
/// that lies along a roof's edge or a wall's face, locked to it; to the one `hints` names for its line (what it was picked on)
/// first ([`lock_line`]).
pub fn locks_of(m: &Model, sketch: &[SketchLine], picked: &[usize], hints: &[Lock]) -> Vec<Lock> {
    sketch
        .iter()
        .enumerate()
        .filter(|(i, _)| picked.contains(i))
        .filter_map(|(i, l)| lock_line(m, l, i, hints.iter().find(|k| k.line == i)))
        .take(MAX_LOCKS)
        .collect()
}

/// `p` moved square onto the line through `c`.
fn project(p: P2, [a, b]: [P2; 2]) -> P2 {
    let d = (b - a).unit();
    a + d * (p - a).dot(d)
}

/// Where the lines through `p` and `q` cross, unless they run the same way.
fn cross_at([a, b]: [P2; 2], [c, d]: [P2; 2]) -> Option<P2> {
    let (u, v) = (b - a, d - c);
    let den = u.cross(v);
    (den.abs() > 1e-9 * u.length().max(1.0) * v.length().max(1.0)).then(|| a + u * ((c - a).cross(v) / den))
}

/// `sketch` with its locked lines moved onto their hosts as they stand in `m`, and the lines they meet at their ends
/// lengthened or shortened along themselves to meet them: none when nothing moves, or a host is gone.
pub fn followed(m: &Model, sketch: &[SketchLine], locks: &[Lock]) -> Option<Vec<SketchLine>> {
    let mut lines: Vec<Option<[P2; 2]>> = sketch.iter().map(straight).collect();
    let mut carriers: Vec<Option<[P2; 2]>> = vec![None; lines.len()];
    let mut moved = false;
    for lock in locks {
        let (Some(Some(l)), Some(c)) = (lines.get(lock.line).copied(), carrier(m, lock)) else { continue };
        if !lies_on(l, c) || l.iter().any(|p| project(*p, c).dist(*p) > 1e-6) {
            moved = true;
        }
        if let Some(slot) = carriers.get_mut(lock.line) {
            *slot = Some(c);
        }
    }
    if !moved {
        return None;
    }
    let old = lines.clone();
    // Each locked line onto its host, its ends moved square onto it.
    for (i, c) in carriers.iter().enumerate() {
        if let (Some(c), Some(Some(l))) = (c, lines.get_mut(i)) {
            *l = [project(l[0], *c), project(l[1], *c)];
        }
    }
    // Where two lines met, they meet again: where the lines they lie on cross, or at the locked one's end.
    let n = old.len();
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            let (Some(Some(oi)), Some(Some(oj))) = (old.get(i).copied(), old.get(j).copied()) else { continue };
            for ei in 0..2 {
                for ej in 0..2 {
                    if oi[ei].dist(oj[ej]) > TOL || (carriers[i].is_none() && carriers[j].is_none()) {
                        continue;
                    }
                    let (Some(Some(li)), Some(Some(lj))) = (lines.get(i).copied(), lines.get(j).copied()) else { continue };
                    let at = match cross_at(li, lj) {
                        Some(x) => x,
                        None if carriers[i].is_some() => li[ei],
                        None => lj[ej],
                    };
                    if !at.is_finite() {
                        continue;
                    }
                    if let Some(Some(l)) = lines.get_mut(i) {
                        l[ei] = at;
                    }
                    if let Some(Some(l)) = lines.get_mut(j) {
                        l[ej] = at;
                    }
                }
            }
        }
    }
    Some(
        sketch
            .iter()
            .zip(&lines)
            .map(|(was, now)| match now {
                Some([a, b]) => SketchLine { curve: Curve::line(*a, *b), ..was.clone() },
                None => was.clone(),
            })
            .collect(),
    )
}

/// The soffit's locks still true of `sketch` as it is drawn now: those whose line still lies along its host.
pub fn locks_kept(m: &Model, sketch: &[SketchLine], locks: &[Lock]) -> Vec<Lock> {
    locks
        .iter()
        .filter(|k| {
            let line = sketch.get(k.line).and_then(straight);
            line.zip(carrier(m, k)).is_some_and(|(l, c)| lies_on(l, c))
        })
        .cloned()
        .collect()
}

/// Whether the command turned wall `host` to run the other way along the same direction, as Flip does.
fn reversed(m: &Model, before: &Model, host: Guid) -> bool {
    let (Some(now), Some(was)) = (m.wall(host), before.wall(host)) else { return false };
    let (u, v) = ((now.end - now.start).unit(), (was.end - was.start).unit());
    u.dot(v) < 0.0 && u.cross(v).abs() < 1e-6
}

/// How far the eave that soffit `so` is locked to went up from `before` to `m`: the soffit goes up with it, its height under the
/// eave whatever it was. None where the eave is where it was. `locks` are its locks as they stand in `m`, their edges numbered
/// anew.
fn eave_rise(m: &Model, before: &Model, so: &Soffit, locks: &[Lock]) -> Option<f64> {
    so.locks.iter().filter(|k| k.edge.is_some()).find_map(|k| {
        let now = locks.iter().find(|n| n.line == k.line && n.host == k.host)?;
        let by = eave_offset(m, so.level, std::slice::from_ref(now))? - eave_offset(before, so.level, std::slice::from_ref(k))?;
        (by.is_finite() && by.abs() > 1e-6).then_some(by)
    })
}

/// After a command: every soffit whose locked lines' hosts moved follows them, its sketch redrawn ([`followed`]) and its
/// outline solved again from it; one whose sketch would no longer close keeps its outline. One locked to an eave goes up
/// and down with it ([`eave_rise`]). A lock whose host is gone goes.
pub(crate) fn keep(s: &mut crate::engine::Session, before: &Model, redrawn: bool, followed_roofs: &crate::pick_walls::Roofs) {
    let m = &s.model;
    let mut changes: Vec<(Id, Soffit)> = Vec::new();
    // Only a soffit the command touched, or one locked to a roof or a wall it touched, has anything to do.
    let changed = match m.changed_since(before) {
        crate::ids::Changed::Ids(ids) => Some(ids),
        crate::ids::Changed::All => None,
    };
    // A level moved takes the eaves of its roofs with it, which it doesn't touch.
    let levels = changed.as_ref().is_some_and(|ids| ids.iter().any(|id| matches!(m.elements.get(*id), Some(Element::Level(_)))));
    let soffits: Vec<Id> = m.lookup().rare("soffit").collect();
    for id in soffits {
        let Some(Element::Soffit(so)) = m.elements.get(id) else { continue };
        if so.locks.is_empty() {
            continue;
        }
        if let Some(ids) = &changed
            && !levels
            && !ids.contains(&id)
            && !so.locks.iter().any(|k| before.elements.id(k.host).is_none_or(|h| ids.contains(&h)))
        {
            continue;
        }
        let mut next = so.clone();
        // A roof whose footprint changed numbers its edges anew. Where the command gave the outline again (`redrawn`), each
        // lock goes to the edge its line still lies along (drawn from another corner, or an edge cut in two); else, and where
        // none, with its edge to its new number (`fascia::remap_edges`: moved, turned, mirrored); it lets go where the edge
        // is gone. A roof that then followed its walls numbered them again, by its own sketch's lines.
        let mut divided: Vec<(Lock, Vec<usize>)> = Vec::new();
        next.locks = next
            .locks
            .iter()
            .filter_map(|k| {
                let Some(edge) = k.edge else { return Some(k.clone()) };
                let host = m.elements.id(k.host);
                let now = host.and_then(|id| m.elements.get(id));
                let was = before.elements.id(k.host).and_then(|id| before.elements.get(id));
                let (Some(Element::Roof(now)), Some(Element::Roof(was))) = (now, was) else { return Some(k.clone()) };
                let on = host.and_then(|id| followed_roofs.get(&id));
                // The roof as the command left it, before it followed its walls: the soffit's lines still lie along that.
                let then = on.map_or(now, |(then, _)| then);
                let pick = if then.edges().eq(was.edges()) {
                    edge
                } else {
                    let line = next.sketch.get(k.line).and_then(straight);
                    let along = line.filter(|_| redrawn).and_then(|l| {
                        then.edges()
                            .enumerate()
                            .map(|(e, (a, b))| (e, overlap(l, [a, b])))
                            .filter(|(_, o)| *o > ON)
                            .max_by(|x, y| x.1.total_cmp(&y.1))
                            .map(|(e, _)| e)
                    });
                    along.or_else(|| crate::fascia::remap_edges(was, then, &[edge], redrawn).first().copied())?
                };
                let Some((_, from)) = on else { return Some(Lock { edge: Some(pick), ..k.clone() }) };
                let to: Vec<usize> = from.iter().enumerate().filter(|(_, was)| was.contains(&pick)).map(|(j, _)| j).collect();
                // An edge of a round eave drawn in another number of edges now: several of them, or one it shares.
                if to.len() > 1 || to.iter().any(|j| from.get(*j).is_some_and(|was| was.len() > 1)) {
                    divided.push((Lock { edge: Some(pick), ..k.clone() }, to));
                    return None;
                }
                Some(Lock { edge: Some(*to.first()?), ..k.clone() })
            })
            .collect();
        if !divided.is_empty() {
            (next.sketch, next.locks) = divided_again(m, next.sketch, next.locks, divided);
        }
        next.locks.retain(|k| carrier(m, k).is_some());
        let was = before.elements.get(id);
        if was.is_none() {
            // Made by the command (copied, pasted, mirrored): each lock stays on its host where its line still lies along it,
            // goes to what it lies along now (the roof or the wall copied with it), or lets go; it is never pulled back.
            next.locks = next.locks.iter().filter_map(|k| next.sketch.get(k.line).and_then(|l| lock_line(m, l, k.line, Some(k)))).collect();
        } else if was.is_some_and(|w| w != &Element::Soffit(so.clone())) {
            // The command moved or redrew the soffit itself: what it left off its hosts is no longer locked to them.
            next.locks = locks_kept(m, &next.sketch, &next.locks);
        } else {
            // A wall run the other way (flipped) has its faces swapped: the soffit stays on the side it was on, as a floor
            // picked on the wall does.
            for k in &mut next.locks {
                if reversed(m, before, k.host)
                    && let Some(face) = k.face.as_deref().and_then(walls::Face::parse)
                {
                    k.face = Some(face.flipped().named().to_string());
                }
            }
            if let Some(lines) = followed(m, &next.sketch, &next.locks)
                && let Ok(r) = crate::sketch::solve_one(&lines)
            {
                next.boundary = crate::model::ccw(&r.outer);
                next.openings = r.holes;
                next.sketch = lines;
            } else if next.sketch.len() != so.sketch.len() {
                // It would no longer close: it keeps the sketch it had, and the locks that are still true of it.
                next.sketch.clone_from(&so.sketch);
                next.locks = locks_kept(m, &next.sketch, &so.locks);
            }
            if let Some(by) = eave_rise(m, before, so, &next.locks) {
                next.offset = crate::commands::micron_z(next.offset + by);
            }
        }
        if next != *so {
            changes.push((id, next));
        }
    }
    if changes.is_empty() {
        return;
    }
    let model = s.model_mut();
    for (id, next) in changes {
        if let Some(Element::Soffit(so)) = model.elements.get_mut(id) {
            *so = next;
        }
    }
    // A line more or less has its id and GUID given, or taken out of the library.
    if !model.library_in_step() {
        model.sync_library();
    }
}

/// The `sketch` and `locks` of a soffit whose lines `divided` were locked to edges of a round eave that is drawn in another
/// number of edges now, each with the edges its own became: a line cut into as many as it has now, each locked to one of
/// them, and a line whose edge is another line's now taken out, that other line run on over it. So the sketch has a line for
/// each edge of the round eave again, joined as before, for [`followed`] to put on them.
fn divided_again(
    m: &Model,
    mut sketch: Vec<SketchLine>,
    mut locks: Vec<Lock>,
    mut divided: Vec<(Lock, Vec<usize>)>,
) -> (Vec<SketchLine>, Vec<Lock>) {
    // In the order of the eave's edges, so an edge two came to is the first's.
    divided.sort_by_key(|(k, _)| (k.host, k.edge));
    // The edges taken, each by which line.
    let mut taken: BTreeMap<(Guid, usize), usize> = BTreeMap::new();
    let mut gone: Vec<usize> = Vec::new();
    for (k, to) in divided {
        let Some([a, b]) = sketch.get(k.line).and_then(straight) else { continue };
        let middle = |j: usize| carrier(m, &Lock { edge: Some(j), ..k.clone() }).map_or(P2::default(), |[c, d]| (c + d) * 0.5);
        let mut own: Vec<usize> = to.iter().copied().filter(|j| !taken.contains_key(&(k.host, *j))).collect();
        own.sort_by(|i, j| (middle(*i) - a).dot(b - a).total_cmp(&(middle(*j) - a).dot(b - a)));
        if own.is_empty() {
            // Run the line that has its edge on over it, from the end they share.
            let other = to.iter().find_map(|j| taken.get(&(k.host, *j))).copied();
            if let Some(line) = other.and_then(|i| sketch.get_mut(i))
                && let Some([c, d]) = straight(line)
            {
                let far = |p: P2| if p.dist(a) <= TOL { Some(b) } else { (p.dist(b) <= TOL).then_some(a) };
                match (far(c), far(d)) {
                    (Some(c), _) => line.curve = Curve::line(c, d),
                    (None, Some(d)) => line.curve = Curve::line(c, d),
                    (None, None) => {}
                }
                gone.push(k.line);
            }
            continue;
        }
        let parts = own.len();
        let at = |n: usize| if n == parts { b } else { a + (b - a) * (n as f64 / parts as f64) };
        for (n, j) in own.into_iter().enumerate() {
            let curve = Curve::line(at(n), at(n + 1));
            let line = if n == 0 { k.line } else { sketch.len() };
            match sketch.get_mut(line) {
                Some(l) => l.curve = curve,
                None => {
                    let Some(was) = sketch.get(k.line).cloned() else { continue };
                    sketch.push(SketchLine { id: 0, guid: Guid::from_u128(0), curve, ..was });
                }
            }
            taken.insert((k.host, j), line);
            locks.push(Lock { line, edge: Some(j), ..k.clone() });
        }
    }
    // The lines taken out leave the ones after them, and their locks, with a lower number.
    locks.retain(|k| !gone.contains(&k.line));
    for k in &mut locks {
        k.line -= gone.iter().filter(|g| **g < k.line).count();
    }
    locks.sort_by_key(|k| k.line);
    let kept = sketch.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
    (kept, locks)
}

impl Model {
    /// A soffit as the floor its top makes, which then gives its planes, its slab and its slope. Its Height Offset From Level is its underside's, as Revit's (a 4" soffit at
    /// 10'-0" has its bottom face at 10'-0"): the top is a thickness, plumb across the slope, over it.
    pub fn soffit_as_floor(&self, so: &Soffit) -> Floor {
        let mut f = self.soffit_underside(so);
        let top = self.floor_top(&f);
        let rise = self.soffit_thickness(so) * (1.0 + top.g.0 * top.g.0 + top.g.1 * top.g.1).sqrt();
        f.offset += rise;
        f
    }

    /// The floor a soffit's underside would be, at its Height Offset From Level.
    fn soffit_underside(&self, so: &Soffit) -> Floor {
        Floor {
            imported: None,
            type_name: String::new(),
            level: so.level,
            boundary: crate::model::ccw(&so.boundary),
            openings: so.openings.clone(),
            offset: so.offset,
            slope: so.slope,
            arrow: so.arrow,
            structural: false,
            exterior: false,
            hardscape: None,
            pattern_origin: P2::default(),
            pattern_angle: 0.0,
            pattern_scale: Default::default(),
            pattern_lock: None,
            sketch: Vec::new(),
            shape: Default::default(),
            framing: None,
            framing_angle: None,
            framing_edits: Vec::new(),
            params: BTreeMap::new(),
            joined_by: Vec::new(),
            void_cuts: Vec::new(),
            compositions: Vec::new(),
            outlines: Vec::new(),
            shaft_exclusions: Vec::new(),
        }
    }

    /// A soffit's thickness, mm: its type's.
    pub fn soffit_thickness(&self, so: &Soffit) -> f64 {
        self.types.soffit.get(&so.type_name).map_or(0.0, |x| x.thickness)
    }

    /// A soffit's top: its thickness over its underside, level or rising along its slope arrow.
    pub fn soffit_top(&self, so: &Soffit) -> walls::Plane {
        self.floor_top(&self.soffit_as_floor(so))
    }

    /// A soffit's pieces in plan, each a bottom face and how far it rises to its top: its thickness under its top, plumb
    /// across its slope.
    pub fn soffit_slabs(&self, so: &Soffit) -> Vec<(Vec<[f64; 3]>, f64)> {
        let f = self.soffit_as_floor(so);
        let top = self.floor_top(&f);
        let across = (1.0 + top.g.0 * top.g.0 + top.g.1 * top.g.1).sqrt();
        let rise = self.soffit_thickness(so) * across;
        self.floor_faces(&f)
            .into_iter()
            .map(|(ring, top)| {
                let bottom = walls::Plane { z: top.z - rise, ..top };
                (bottom.lift(&ring), rise)
            })
            .collect()
    }
}

/// The arrow a sketch line said to define the slope stands for: from its middle square across it into the outline `ring`, the
/// way a roof's slope-defining edge rises.
pub fn arrow_of(l: &SketchLine, ring: &[P2]) -> Option<[P2; 2]> {
    let [a, b] = straight(l)?;
    let mid = (a + b) * 0.5;
    let n = (b - a).unit().perp();
    let len = 1000.0_f64.min(a.dist(b));
    let inside = |q: P2| crate::geom::contains(ring, q);
    let probe = (a.dist(b) * 0.01).clamp(1.0, 10.0);
    if inside(mid + n * probe) {
        Some([mid, mid + n * len])
    } else if inside(mid - n * probe) {
        Some([mid, mid - n * len])
    } else {
        None
    }
}

/// Why soffit `so` can't be, if it can't: a lock that names no line of its sketch, or a host that isn't a roof's edge or a
/// wall's face; its type, level, outline and numbers are checked with a floor's (`Model::check`).
pub(crate) fn check(m: &Model, so: &Soffit, who: &str) -> Result<(), String> {
    if so.locks.len() > MAX_LOCKS {
        return Err(format!("{who}: it has {} locked lines; a soffit holds up to {MAX_LOCKS}", so.locks.len()));
    }
    for (n, k) in so.locks.iter().enumerate() {
        if k.line >= so.sketch.len() {
            return Err(format!("{who}: lock {n} names line {}, and its sketch has {}", k.line, so.sketch.len()));
        }
        if so.locks[..n].iter().any(|o| o.line == k.line) {
            return Err(format!("{who}: line {} is locked twice", k.line));
        }
        match (m.elements.id(k.host).and_then(|id| m.elements.get(id)), k.edge, k.face.as_deref()) {
            (Some(Element::Roof(r)), Some(e), None) if e < r.edges().count() => {}
            (Some(Element::Wall(_)), None, Some(f)) if walls::Face::parse(f).is_some_and(|f| f != walls::Face::Centre) => {}
            (None, ..) => {}
            _ => return Err(format!("{who}: lock {n} isn't a roof's edge (`edge`) or a wall's face (`face`)")),
        }
    }
    Ok(())
}

/// The soffit type a new project has, and a soffit is given when none is named: a 3/4" (19 mm) board.
pub const DEFAULT_TYPE: &str = "Soffit - 19mm";

/// [`DEFAULT_TYPE`]: one layer, 19 mm thick.
pub fn default_type() -> crate::model::FloorType {
    crate::model::FloorType { thickness: 19.0, layers: Vec::new(), ..Default::default() }
}

/// One item of a loop of picks: a roof's edge, a wall's face, or a line drawn, each standing for the line it lies on.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Pick {
    Roof(RoofPick),
    Wall(WallPick),
    Line([P2; 2]),
}

/// A roof's footprint edge `edge`, picked: Pick Roof Edges.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofPick {
    pub roof: serde_json::Value,
    pub edge: usize,
}

/// A wall's face `face` (its exterior finish when left out), picked: Pick Walls.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallPick {
    pub wall: serde_json::Value,
    #[serde(default)]
    pub face: Option<String>,
}

/// A sketch's lines, those picked on a roof or a wall by their place, and the roof edges and wall faces they were picked on.
pub type Picked = (Vec<SketchLine>, Vec<usize>, Vec<Lock>);

/// The sketch lines loops of picks make, as Pick Roof Edges and Pick Walls with the lines trimmed to meet: each pick the line
/// it lies on, from where it crosses the one before in its loop to where it crosses the one after; which of them were picked
/// on a roof or a wall rather than drawn; and the roof edge or wall face each was picked on, its host.
pub fn lines_of_loops(m: &Model, loops: &[Vec<Pick>], id_of: &dyn Fn(&serde_json::Value) -> Result<Id, String>) -> Result<Picked, String> {
    let mut out = Vec::new();
    let mut picked = Vec::new();
    let mut hosts = Vec::new();
    for (n, picks) in loops.iter().enumerate() {
        if picks.len() < 3 || picks.len() > crate::model::MAX_POINTS {
            return Err(format!("loop {n} has {} picks; a loop closes with 3 to {}", picks.len(), crate::model::MAX_POINTS));
        }
        let mut carriers = Vec::with_capacity(picks.len());
        let mut on = Vec::with_capacity(picks.len());
        for (i, pick) in picks.iter().enumerate() {
            let c = match pick {
                Pick::Roof(RoofPick { roof, edge }) => {
                    let id = id_of(roof)?;
                    let Some(Element::Roof(r)) = m.elements.get(id) else { return Err(format!("loop {n} pick {i}: {id} isn't a roof")) };
                    let count = r.edges().count();
                    let c =
                        r.edges().nth(*edge).map(|(a, b)| [a, b]).ok_or_else(|| {
                            format!("loop {n} pick {i}: roof {id} has edges 0 to {}, not {edge}", count.saturating_sub(1))
                        })?;
                    on.push(m.elements.guid(id).map(|host| Lock { line: 0, host, edge: Some(*edge), face: None }));
                    c
                }
                Pick::Wall(WallPick { wall, face }) => {
                    let id = id_of(wall)?;
                    let Some(Element::Wall(w)) = m.elements.get(id) else { return Err(format!("loop {n} pick {i}: {id} isn't a wall")) };
                    if w.arc != 0.0 {
                        return Err(format!("loop {n} pick {i}: wall {id} is curved; pick a straight wall or draw the line"));
                    }
                    let name = face.as_deref().unwrap_or("exterior-finish");
                    let face = walls::Face::parse(name).filter(|f| *f != walls::Face::Centre).ok_or_else(|| {
                        format!(
                            "loop {n} pick {i}: `face` is exterior-finish, interior-finish, exterior-core or interior-core, not {name:?}"
                        )
                    })?;
                    let points = walls::face_line(m, id, face, 0.0).map(|c| c.points()).unwrap_or_default();
                    let c = match (points.first(), points.last()) {
                        (Some(a), Some(b)) if a.dist(*b) > TOL => [*a, *b],
                        _ => return Err(format!("loop {n} pick {i}: wall {id} has no line on its {}", face.named())),
                    };
                    on.push(m.elements.guid(id).map(|host| Lock { line: 0, host, edge: None, face: Some(face.named().to_string()) }));
                    c
                }
                Pick::Line([a, b]) if a.is_finite() && b.is_finite() && a.dist(*b) > TOL => {
                    on.push(None);
                    [*a, *b]
                }
                Pick::Line(_) => return Err(format!("loop {n} pick {i}: a line's two ends are apart, finite points")),
            };
            carriers.push(c);
        }
        let k = carriers.len();
        let mut corners = Vec::with_capacity(k);
        for i in 0..k {
            let (a, b) = (carriers[i], carriers[(i + 1) % k]);
            let x = cross_at(a, b).ok_or_else(|| {
                format!("loop {n}: picks {i} and {} run the same way and never meet; put a line between them", (i + 1) % k)
            })?;
            if !x.is_finite() || x.0.abs() > crate::model::MAX_COORD || x.1.abs() > crate::model::MAX_COORD {
                return Err(format!("loop {n}: picks {i} and {} meet too far away", (i + 1) % k));
            }
            corners.push(x);
        }
        for (i, pick) in picks.iter().enumerate() {
            if !matches!(pick, Pick::Line(_)) {
                picked.push(out.len());
            }
            if let Some(Some(host)) = on.get(i) {
                hosts.push(Lock { line: out.len(), ..host.clone() });
            }
            out.push(SketchLine::new(corners[(i + k - 1) % k], corners[i]));
        }
    }
    Ok((out, picked, hosts))
}

/// How far under a roof's eave a new soffit of type `type_name`, sloped at `slope` degrees, starts: its thickness, plumb, so
/// that its board is under the rafter tails it is nailed to and not inside the roof.
fn eave_drop(m: &Model, type_name: &str, slope: f64) -> f64 {
    m.types.soffit.get(type_name).map_or(0.0, |t| t.thickness) / slope.to_radians().cos().max(1e-6)
}

/// Where a new soffit of type `type_name`, sloped at `slope` degrees, starts under an eave whose underside is at `eave`: its
/// underside, to the micron.
pub fn under_eave(m: &Model, eave: f64, type_name: &str, slope: f64) -> f64 {
    crate::commands::micron_z(eave - eave_drop(m, type_name, slope))
}

/// How high over `level` the underside of the roof is at the first of `hosts` that is a level eave: where the top of a soffit
/// picked on them starts ([`under_eave`]). None without one (only walls or rakes).
pub fn eave_offset(m: &Model, level: Guid, hosts: &[Lock]) -> Option<f64> {
    hosts.iter().find_map(|k| {
        let Some(Element::Roof(r)) = m.elements.id(k.host).and_then(|id| m.elements.get(id)) else { return None };
        let edge = k.edge.filter(|e| crate::fascia::not_an_eave(m, r, *e).is_none())?;
        // That eave's own height, as its cut ends it: where a fascia's and a gutter's underside are.
        Some(crate::fascia::eave_origin(m, r, edge, crate::fascia::FasciaAt::Bottom).z - m.elevation(level))
    })
}

/// The roof edge nearest plan point `p`, within `within` mm: the roof, the edge's number (as `Roof::edges` numbers them) and its
/// line. What Pick Roof Edges lights and picks; any edge of the footprint, an eave or a rake, as Revit's does.
pub fn roof_edge_near(m: &Model, p: P2, within: f64) -> Option<(Id, usize, [P2; 2])> {
    if !p.is_finite() || !within.is_finite() {
        return None;
    }
    let mut best: Option<(f64, Id, usize, [P2; 2])> = None;
    for id in m.rare("roof") {
        let Some(Element::Roof(r)) = m.elements.get(id) else { continue };
        for (k, (a, b)) in r.edges().enumerate() {
            let d = crate::geom::dist_to_segment(p, a, b);
            if d <= within && best.is_none_or(|(bd, ..)| d < bd) {
                best = Some((d, id, k, [a, b]));
            }
        }
    }
    best.map(|(_, id, k, l)| (id, k, l))
}
