//! Pick Walls lines that stay on their walls (#680): Revit's sketch line associated with the wall it was picked from. A
//! floor's lines and a roof's follow their walls alike; a roof's edges keep their slopes, plate offsets, gables, fascias and gutters.
//!
//! A floor's sketch line made by Pick Walls holds the wall, the face of it it was picked on (finish or core, either side, or
//! the centre line) and the Offset out from that face ([`Picked`]). The line lies on that face's line ([`walls::face_line`]),
//! run on at each end to meet the line it joins there ([`fit`]). After each command ([`follow`]), a floor whose picked walls
//! the command changed (moved, turned, flipped, given another type or other layers) is fitted again and its outline solved
//! again from its sketch, in the same undo step; the lines that meet a picked line at its ends run on along themselves to
//! meet it. A floor whose own sketch the command changed keeps the picks that still lie on their walls' faces (moved with
//! its walls), and lets the others go, as a line drawn by hand is no longer picked. A wall deleted leaves its lines where
//! they are, no longer picked, and the reply's `warning` says so.

use serde::{Deserialize, Serialize};

use crate::curves::Curve;
use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{Element, MAX_COORD, Model};
use crate::sketch::SketchLine;
use crate::walls::{self, Face};

/// How far a picked line's ends may lie from its wall's face line and still lie on it, mm.
const ON: f64 = 0.01;

/// Where a sketch line was picked: wall `wall`'s `face`, `offset` mm out from it (away from the wall; the centre line's to
/// its exterior side), as Pick Walls' Offset and "Extend into wall (to core)" place it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picked {
    pub wall: Guid,
    #[serde(with = "face_name")]
    pub face: Face,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A wall face as a file and a command name it: `exterior-core`, `interior-finish`, `centre`, ….
mod face_name {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::walls::Face;

    pub fn serialize<S: Serializer>(f: &Face, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(f.named())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Face, D::Error> {
        let name = String::deserialize(d)?;
        Face::parse(&name).ok_or_else(|| {
            let names: Vec<&str> = Face::ALL.iter().map(|f| f.named()).collect();
            serde::de::Error::custom(format!("a picked line's `face` is one of {}, not `{name}`", names.join(", ")))
        })
    }
}

/// The line `p` names now: its wall's face line, out by its offset; none when the wall is gone or can't place one.
pub fn carrier(m: &Model, p: &Picked) -> Option<Curve> {
    let id = m.elements.id(p.wall)?;
    m.wall(id)?;
    walls::face_line(m, id, p.face, p.offset)
}

/// A command's `picked` as the model keeps it: its wall named by id or GUID, which must be a wall. Why not, as a command
/// says it.
pub(crate) fn resolve(m: &Model, v: &serde_json::Value, at: &str) -> Result<serde_json::Value, String> {
    let mut v = v.clone();
    let Some(o) = v.as_object_mut() else { return Err(format!("{at}: `picked` is {{wall, face, offset?}}")) };
    let wall = o.get("wall").cloned().unwrap_or_default();
    let id = match &wall {
        serde_json::Value::Number(n) => n.as_u64().filter(|id| m.elements.get(*id).is_some()),
        serde_json::Value::String(g) => Guid::parse(g).and_then(|g| m.elements.id(g)),
        _ => None,
    }
    .ok_or_else(|| format!("{at}: `picked`'s `wall` {wall} is no element: give a wall's id or GUID"))?;
    if m.wall(id).is_none() {
        let what = m.elements.get(id).map_or("nothing", Element::category);
        return Err(format!("{at}: `picked`'s `wall` {id} isn't a wall, it's a {what}"));
    }
    if let Some(off) = o.get("offset").filter(|x| !x.is_null()) {
        let ok = off.as_f64().is_some_and(|x| x.is_finite() && x.abs() <= MAX_COORD);
        if !ok {
            return Err(format!("{at}: `picked`'s `offset` is mm, within ±{MAX_COORD}, not {off}"));
        }
    }
    o.insert("wall".into(), serde_json::json!(m.guid(id)));
    Ok(v)
}

/// Whether line `l` lies on the face `p` names, as Pick Walls placed it: run on or cut back along it, never off it.
pub fn lies_on_face(m: &Model, p: &Picked, l: &Curve) -> bool {
    m.elements.id(p.wall).and_then(|id| walls::face_line_plan(m, id, p.face, p.offset)).is_some_and(|c| lies_on(l, &c))
}

/// Whether `c` is straight, and its ends.
fn straight(c: &Curve) -> Option<[P2; 2]> {
    (c.kind() == "line").then(|| [c.start(), c.end()])
}

/// Whether line `l` lies on the face line `on`: both ends on it (on its run, for a straight one).
fn lies_on(l: &Curve, on: &Curve) -> bool {
    match (straight(l), straight(on)) {
        (Some([a, b]), Some([c, d])) => {
            let dir = (d - c).unit();
            c.dist(d) > 0.0 && [a, b].iter().all(|p| (*p - c).cross(dir).abs() <= ON)
        }
        _ => [l.start(), l.end(), l.middle()].iter().all(|p| on.dist(*p) <= ON),
    }
}

/// Line `l`, picked on curve `c`, run the way it was drawn: `c` turned round where `l` starts nearer `c`'s end.
fn oriented(l: &SketchLine, c: Curve) -> Curve {
    let (s, e) = (l.start(), l.end());
    if s.dist(c.end()) + e.dist(c.start()) < s.dist(c.start()) + e.dist(c.end()) { c.reversed() } else { c }
}

/// The sketch's picked lines each put on its wall's face as it is now, and run on at its ends to meet the lines it joined
/// there (each of those run on along itself to meet it); a picked line whose wall is gone is drawn, no longer picked, where it
/// was. Two lines join where their ends were within the sketch's tolerance of each other; a free end of a picked line is its
/// face line's. A curved line it meets keeps its end, and the picked line runs to it.
pub fn fit(m: &Model, lines: &[SketchLine]) -> Vec<SketchLine> {
    let carriers = lines.iter().map(|l| l.picked.as_ref().and_then(|p| carrier(m, p)).map(|c| oriented(l, c))).collect();
    placed(lines, carriers)
}

/// The sketch `lines` of the roof outline `region`, some picked on walls, moved `by` mm out from the roof (a roof's Overhang
/// over the lines it was drawn on): a picked line by its Offset, whichever face it is on, and a straight line drawn by
/// hand along with them; joined as they were ([`fit`]). A curve drawn by hand stays where it is.
pub(crate) fn push_out(m: &Model, lines: &[SketchLine], region: &geom::Region, by: f64) -> Vec<SketchLine> {
    let inside = |p: P2| geom::contains(&region.outer, p) && !region.holes.iter().any(|h| geom::contains(h, p));
    // Whether going way `n` from the middle of line `l` goes into the roof.
    let into = |l: &SketchLine, n: P2| {
        let mid = l.middle();
        n.is_finite() && inside(mid + n * 10.0) && !inside(mid - n * 10.0)
    };
    let mut lines = lines.to_vec();
    let carriers = lines
        .iter_mut()
        .map(|l| match l.picked {
            Some(p) => {
                let (at, out) = (carrier(m, &p)?, carrier(m, &Picked { offset: p.offset + 1.0, ..p })?);
                let by = if into(l, (out.middle() - at.middle()).unit()) { -by } else { by };
                let p = Picked { offset: p.offset + by, ..p };
                l.picked = Some(p);
                carrier(m, &p).map(|c| oriented(l, c))
            }
            None => {
                let [a, b] = straight(&l.curve)?;
                let n = (b - a).unit().perp();
                let n = if into(l, n) { n * -by } else { n * by };
                n.is_finite().then(|| Curve::line(a + n, b + n))
            }
        })
        .collect();
    placed(&lines, carriers)
}

/// `lines` each put on its carrier, where it has one, and joined at the ends they shared; a picked line without one is
/// drawn, no longer picked.
fn placed(lines: &[SketchLine], carriers: Vec<Option<Curve>>) -> Vec<SketchLine> {
    let mut out: Vec<SketchLine> = lines.to_vec();
    for (l, c) in out.iter_mut().zip(&carriers) {
        if c.is_none() {
            l.picked = None;
        }
    }
    if carriers.iter().all(Option::is_none) {
        return out;
    }
    // Each end, where it was: (line, at its end, the point).
    let ends: Vec<(usize, bool, P2)> = lines.iter().enumerate().flat_map(|(i, l)| [(i, false, l.start()), (i, true, l.end())]).collect();
    // The new place of each end, where a picked line moves it.
    let mut moved: Vec<[Option<P2>; 2]> = vec![[None, None]; lines.len()];
    let mut done = vec![false; ends.len()];
    for (k, &(i, _, at)) in ends.iter().enumerate() {
        if done[k] {
            continue;
        }
        // The ends that meet here.
        let here: Vec<usize> =
            (0..ends.len()).filter(|&j| !done[j] && ends[j].2.dist(at) <= crate::model::TOL && (j == k || ends[j].0 != i)).collect();
        for &j in &here {
            done[j] = true;
        }
        if !here.iter().any(|&j| carriers[ends[j].0].is_some()) {
            continue;
        }
        // Where the picked line's own face line ends there.
        let own_end = |j: usize| {
            let (line, at_end, _) = ends[j];
            carriers[line].as_ref().map(|c| if at_end { c.end() } else { c.start() })
        };
        // The straight runs that meet here (a picked one's face line, a drawn one as it is), and the ends that stay put.
        let mut runs: Vec<[P2; 2]> = Vec::new();
        let mut fixed: Option<P2> = None;
        for &j in &here {
            let line = ends[j].0;
            match &carriers[line] {
                Some(c) => match straight(c) {
                    Some(run) => runs.push(run),
                    None => fixed = fixed.or_else(|| own_end(j)),
                },
                None => match straight(&lines[line].curve) {
                    Some(run) => runs.push(run),
                    None => fixed = fixed.or(Some(ends[j].2)),
                },
            }
        }
        let x = fixed
            .or_else(|| match runs.as_slice() {
                [a, b, ..] => geom::line_intersection(a[0], a[1], b[0], b[1]),
                _ => None,
            })
            .or_else(|| here.iter().find_map(|&j| own_end(j)));
        let Some(x) = x else { continue };
        for &j in &here {
            let (line, at_end, _) = ends[j];
            moved[line][usize::from(at_end)] = Some(x);
        }
    }
    for (i, l) in out.iter_mut().enumerate() {
        let [s, e] = moved[i];
        match (&carriers[i], straight(&lines[i].curve)) {
            (Some(c), _) => match straight(c) {
                Some([a, b]) => l.curve = Curve::line(s.unwrap_or(a), e.unwrap_or(b)),
                None => l.curve = c.clone(),
            },
            (None, Some([a, b])) if s.is_some() || e.is_some() => l.curve = Curve::line(s.unwrap_or(a), e.unwrap_or(b)),
            _ => {}
        }
    }
    out
}

/// Picked straight lines `only` of the same Offset run on to each other at the corners they share, as Pick Walls joins a line
/// it places to those already there: of each pair, the ends nearest each other, within the walls' thickness and twice the
/// offset, meet where the lines cross. So a contour picked wall by wall closes instead of leaving gaps or crossing at its ends.
pub fn join_corners(m: &Model, lines: &mut [SketchLine], only: &[usize]) {
    for (n, &ia) in only.iter().enumerate() {
        for &ib in &only[n + 1..] {
            let (Some(la), Some(lb)) = (lines.get(ia), lines.get(ib)) else { continue };
            let (Some(pa), Some(pb)) = (la.picked, lb.picked) else { continue };
            if (pa.offset - pb.offset).abs() > crate::model::TOL {
                continue;
            }
            let (Some([as_, ae]), Some([bs, be])) = (straight(&la.curve), straight(&lb.curve)) else { continue };
            let thick = [pa.wall, pb.wall]
                .into_iter()
                .filter_map(|g| m.wall(g))
                .map(|w| {
                    let (ext, int) = walls::faces(m, w);
                    (ext - int).abs()
                })
                .fold(crate::model::TOL, f64::max);
            let reach = thick + 2.0 * pa.offset.abs() + crate::model::TOL;
            // A line on one side of the corner and one on the other end on its diagonal. The faces' names don't say so: a wall
            // drawn the other way round has its outside inside.
            let diagonal = std::f64::consts::SQRT_2 * reach;
            let mut best: Option<(f64, bool, bool)> = None;
            for (a_start, b_start) in [(true, true), (true, false), (false, true), (false, false)] {
                let ap = if a_start { as_ } else { ae };
                let bp = if b_start { bs } else { be };
                let d = ap.dist(bp);
                if d <= diagonal && best.is_none_or(|(best, _, _)| d < best) {
                    best = Some((d, a_start, b_start));
                }
            }
            let Some((_, a_start, b_start)) = best else { continue };
            let (ap, bp) = (if a_start { as_ } else { ae }, if b_start { bs } else { be });
            let Some(x) = geom::line_intersection(as_, ae, bs, be) else { continue };
            if x.dist(ap) > reach || x.dist(bp) > reach {
                continue;
            }
            if let Some(l) = lines.get_mut(ia) {
                l.curve = if a_start { Curve::line(x, ae) } else { Curve::line(as_, x) };
            }
            if let Some(l) = lines.get_mut(ib) {
                l.curve = if b_start { Curve::line(x, be) } else { Curve::line(bs, x) };
            }
        }
    }
}

/// Whether two sketches are the same lines, to a micron: what [`follow`] leaves alone.
fn same(a: &[SketchLine], b: &[SketchLine]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.picked == y.picked && {
                let (p, q) = (x.points(), y.points());
                p.len() == q.len() && p.iter().zip(&q).all(|(u, v)| u.dist(*v) <= 1e-3)
            }
        })
}

/// Whether wall `g` is as it was before the command: the same wall, of the same type.
fn unchanged(m: &Model, before: &Model, g: Guid) -> bool {
    let (now, was) = (m.wall(g), before.wall(g));
    match (now, was) {
        (Some(a), Some(b)) => a == b && m.types.wall.get(&a.type_name) == before.types.wall.get(&b.type_name),
        _ => false,
    }
}

/// What [`follow`] did: what the reply's `warning` says, and the roofs it gave another outline.
#[derive(Default)]
pub(crate) struct Followed {
    pub said: Vec<String>,
    pub roofs: Roofs,
}

/// The roofs that followed their walls in this command, by id, each as it was just before it did, and for each of its edges
/// now, those it was then ([`edges_from`]).
pub(crate) type Roofs = std::collections::BTreeMap<Id, (crate::model::Roof, Vec<Vec<usize>>)>;

/// The edges now of roof `id` that its edge `edge` before the command is: `was` then and `now` after it, by what the command
/// did to its outline ([`crate::fascia::remap_edges`]), and then, where the roof `followed` its walls, by its sketch's lines.
/// What names a roof's edge by number from another element (a soffit's lock, a downspout) keeps to it by this.
pub(crate) fn edges_now(
    followed: &Roofs,
    id: Id,
    (was, now): (&crate::model::Roof, &crate::model::Roof),
    edge: usize,
    redrawn: bool,
) -> Vec<usize> {
    let Some((then, from)) = followed.get(&id) else { return crate::fascia::remap_edges(was, now, &[edge], redrawn) };
    let then = crate::fascia::remap_edges(was, then, &[edge], redrawn);
    from.iter().enumerate().filter(|(_, was)| was.iter().any(|k| then.contains(k))).map(|(j, _)| j).collect()
}

/// After a command: each floor whose picked walls it changed follows them ([`fit`]), its outline solved again from its sketch;
/// a floor whose own sketch it changed keeps only the picks that still lie on their walls. A wall flipped (run the other way)
/// keeps the floor on the same side of it: the pick names the face on its other side. Says which floors' lines lost their
/// walls, for the reply's `warning`; a floor the change leaves no outline refuses the command, naming it.
pub(crate) fn follow(s: &mut crate::engine::Session, before: &Model) -> Result<Followed, String> {
    let m = &s.model;
    let candidates: Vec<Id> = match m.changed_since(before) {
        crate::ids::Changed::Ids(ids) => {
            // The floors the command changed, and those picked on a wall it changed (by what points at the wall).
            let lookup = m.lookup();
            let mut found: std::collections::BTreeSet<Id> = ids.iter().copied().filter(|id| follows(m.elements.get(*id))).collect();
            for id in &ids {
                if m.wall(*id).is_none() && before.wall(*id).is_none() {
                    continue;
                }
                let g = m.elements.guid(*id).or_else(|| before.elements.guid(*id));
                if let Some(g) = g {
                    found.extend(lookup.referrers(&g).filter(|r| follows(m.elements.get(*r))));
                }
            }
            found.into_iter().collect()
        }
        crate::ids::Changed::All => picked_floors(m),
    };
    let mut said = Vec::new();
    let mut roofs = Roofs::new();
    let mut changes: Vec<(Id, Element)> = Vec::new();
    for id in candidates {
        let Some(e) = m.elements.get(id).filter(|e| follows(Some(e))) else { continue };
        let Some(sketch) = e.sketch() else { continue };
        if sketch.iter().all(|l| l.picked.is_none()) {
            continue;
        }
        let what = e.category();
        let was = before.elements.get(id).filter(|w| w.category() == what).and_then(Element::sketch);
        let mut lines = sketch.clone();
        if was.is_none_or(|w| w != sketch) {
            // Drawn, redrawn or moved by this command: what no longer lies on its wall's face is no longer picked.
            for l in &mut lines {
                if l.picked.as_ref().is_some_and(|p| carrier(m, p).is_none_or(|c| !lies_on(&l.curve, &c))) {
                    l.picked = None;
                }
            }
        } else {
            let moved = lines.iter().filter_map(|l| l.picked.as_ref()).any(|p| !unchanged(m, before, p.wall));
            if !moved {
                continue;
            }
            for l in &mut lines {
                let Some(p) = l.picked.as_mut() else { continue };
                // A wall run the other way (flipped) has its faces swapped: the floor stays on the side it was on.
                if let (Some(now), Some(was)) = (m.wall(p.wall), before.wall(p.wall))
                    && (now.end - now.start).dot(was.end - was.start) < 0.0
                {
                    p.face = p.face.flipped();
                }
            }
            let gone: Vec<Guid> = lines.iter().filter_map(|l| l.picked.as_ref()).map(|p| p.wall).filter(|g| m.wall(*g).is_none()).collect();
            lines = fit(m, &lines);
            for g in gone {
                let wall = before.elements.id(g).unwrap_or_default();
                said.push(format!("{what} {id}: wall {wall} is gone, and the {what}'s edge picked on it stays where it was, drawn"));
            }
        }
        if same(&lines, sketch) {
            continue;
        }
        let r = crate::sketch::solve_one(&lines).map_err(|e| {
            format!(
                "{what} {id} follows the walls its edges were picked on, and they would leave it no outline: {}; \
                 move the walls back, or edit the {what}'s boundary first",
                crate::sketch::say(&e, &crate::sketch::namer(&lines))
            )
        })?;
        let next = match e {
            Element::Floor(f) => {
                let (shape, _) = crate::commands::shape_within(m, f, &r.outer, &r.holes);
                Element::Floor(crate::model::Floor { boundary: r.outer, openings: r.holes, sketch: lines, shape, ..f.clone() })
            }
            Element::Roof(old) => {
                let (new, from) = roof_on(old, r.outer, r.holes, lines);
                roofs.insert(id, (old.clone(), from));
                Element::Roof(new)
            }
            _ => continue,
        };
        changes.push((id, next));
    }
    if !changes.is_empty() {
        let hung = |e: Option<&Element>| if let Some(Element::Roof(r)) = e { r.fascias.len() + r.gutters.len() } else { 0 };
        let model = s.model_mut();
        let mut dropped = false;
        for (id, e) in changes {
            dropped |= hung(Some(&e)) < hung(model.elements.get(id));
            model.elements.insert(id, e);
        }
        // A fascia or a gutter gone takes its id and GUID out of the library, as in `fascia::keep`.
        if dropped && !model.library_in_step() {
            model.sync_library();
        }
    }
    Ok(Followed { said, roofs })
}

/// Whether `e` is of a kind whose picked lines follow their walls: a floor's and a roof's.
fn follows(e: Option<&Element>) -> bool {
    matches!(e, Some(Element::Floor(_) | Element::Roof(_)))
}

/// Roof `old` on its sketch's `lines` as they follow their walls, solved into `outer` and `courtyards`: what each edge held
/// (its slope, plate offset, being a gable, its fascias, its gutters) stays with the edge made from the same line, as Revit's footprint
/// lines keep their properties when a wall moves them; an edge of a line no edge was made from before takes the roof's. With
/// it, for each edge, those it was before.
fn roof_on(
    old: &crate::model::Roof,
    outer: Vec<P2>,
    courtyards: Vec<Vec<P2>>,
    lines: Vec<SketchLine>,
) -> (crate::model::Roof, Vec<Vec<usize>>) {
    // A roof's outline is its lines moved out by its overhang, as the `roof` command makes it (a picked roof's overhang is in
    // its picks' offsets, and 0 here, but a file may say otherwise).
    let d = old.overhang;
    let outer = crate::commands::roof_eaves(&outer, d).unwrap_or(outer);
    let courtyards = courtyards.into_iter().map(|c| crate::commands::roof_eaves(&c, -d).unwrap_or(c)).collect();
    let mut new = crate::model::Roof { boundary: outer, courtyards, sketch: lines, ..old.clone() };
    let from = edges_from(old, &new);
    let carry = |values: &[f64]| -> Vec<f64> {
        if values.is_empty() {
            return Vec::new();
        }
        from.iter().map(|i| i.first().and_then(|i| values.get(*i).copied()).unwrap_or(0.0)).collect()
    };
    new.slopes = carry(&old.slopes);
    new.plate_offsets = carry(&old.plate_offsets);
    new.gables = from.iter().enumerate().filter(|(_, i)| i.first().is_some_and(|i| old.gables.contains(i))).map(|(j, _)| j).collect();
    new.fascias = crate::fascia::carried(&old.fascias, &from);
    new.gutters = crate::gutter::carried(&old.gutters, &from);
    (new, from)
}

/// For each edge of `new`, the edges of `old` it was before: those made from the same line of the sketch, in their order along
/// it. A straight line makes one edge; a curve as many as it is drawn with, which its new radius may change, and each then
/// stands for the ones that lay as far along it. An edge of no line (a file's own overhang moves them all off) is the one of
/// its number, where there are as many.
fn edges_from(old: &crate::model::Roof, new: &crate::model::Roof) -> Vec<Vec<usize>> {
    // The edges made from each line, in their order along it, and those made from none.
    let by_line = |r: &crate::model::Roof| {
        let mut on: std::collections::BTreeMap<usize, Vec<(f64, usize)>> = Default::default();
        let mut off = Vec::new();
        for (i, e) in r.edges().enumerate() {
            match edge_line(e, &r.sketch) {
                Some((line, along)) => on.entry(line).or_default().push((along, i)),
                None => off.push(i),
            }
        }
        for edges in on.values_mut() {
            edges.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        (on, off)
    };
    let ((was, was_off), (now, now_off)) = (by_line(old), by_line(new));
    let mut out = vec![Vec::new(); new.edges().count()];
    for (line, edges) in &now {
        let Some(were) = was.get(line) else { continue };
        for (at, (_, j)) in edges.iter().enumerate() {
            let (first, end) = (at * were.len() / edges.len(), ((at + 1) * were.len()).div_ceil(edges.len()));
            if let (Some(from), Some(were)) = (out.get_mut(*j), were.get(first..end)) {
                from.extend(were.iter().map(|(_, i)| *i));
            }
        }
    }
    if old.edges().count() == out.len() {
        for j in now_off.into_iter().filter(|j| was_off.contains(j)) {
            if let Some(from) = out.get_mut(j) {
                from.push(j);
            }
        }
    }
    out
}

/// The line of `lines` edge `(a, b)` lies along, and how far along it the edge's middle is: a straight one parallel to it, its
/// ends on the line's run, its middle within it; or a curve it is a chord of, counted in the curve's chords.
fn edge_line((a, b): (P2, P2), lines: &[SketchLine]) -> Option<(usize, f64)> {
    let mid = (a + b) * 0.5;
    lines.iter().enumerate().find_map(|(i, l)| {
        let Some([c, d]) = straight(&l.curve) else {
            let drawn = l.points();
            if !crate::sketch::along(&drawn, a, b) {
                return None;
            }
            let chord = drawn.windows(2).position(|w| matches!(w, [c, d] if geom::dist_to_segment(mid, *c, *d) <= crate::model::TOL))?;
            return Some((i, chord as f64));
        };
        let dir = (d - c).unit();
        let t = (mid - c).dot(dir);
        let on = c.dist(d) > 0.0
            && [a, b].iter().all(|p| (*p - c).cross(dir).abs() <= crate::model::TOL)
            && t >= -crate::model::TOL
            && t <= c.dist(d) + crate::model::TOL;
        on.then_some((i, t))
    })
}

/// The floors and roofs with a picked line: a walk over every element, only when the command may have changed any (a type, the
/// settings).
fn picked_floors(m: &Model) -> Vec<Id> {
    m.elements
        .iter()
        .filter(|(_, e)| follows(Some(e)) && e.sketch().is_some_and(|s| s.iter().any(|l| l.picked.is_some())))
        .map(|(id, _)| *id)
        .collect()
}

/// Why a sketch's picks can't be: one on an element whose sketch isn't picked on walls (only a floor's, which follows them, and
/// a roof's, which bears on them as its Rafter or Truss says), or an offset out of range. For `Model::check`.
pub(crate) fn check(e: &Element, who: &str) -> Result<(), String> {
    let Some(sketch) = e.sketch() else { return Ok(()) };
    for (i, l) in sketch.iter().enumerate() {
        let Some(p) = &l.picked else { continue };
        if !matches!(e, Element::Floor(_) | Element::Roof(_)) {
            return Err(format!(
                "{who}: sketch line {i} is `picked` on a wall, and only a floor's or a roof's lines are picked: leave `picked` out"
            ));
        }
        if !p.offset.is_finite() || p.offset.abs() > MAX_COORD {
            return Err(format!("{who}: sketch line {i}'s `picked` `offset` is {}: give mm within ±{MAX_COORD}", p.offset));
        }
    }
    Ok(())
}
