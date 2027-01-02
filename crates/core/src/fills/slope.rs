//! How the surface pattern on each slope of a roof lies, wherever it is seen: in a plan from above, in a section or an elevation from
//! the side. Each slope is a plane of its own, so a pattern is laid in it: along its eave, and up it from there. [`slopes`] is the one
//! place that says where a slope's pattern starts and how far it is turned; the plan and the elevation draw what it says, and the lines
//! of both meet.
//!
//! A slope never told has its courses start at its eave, so slopes with eaves at one height meet along their hips, and what runs up it
//! start at the project's zero. Only a pitched roof by footprint has slopes to lay: each is named by the edge of the footprint it rises
//! from. A flat, a shaped and an extruded roof show their patterns too, where these start of themselves.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Scale;
use super::side::{Shown, SidePattern, Start};
use crate::drawing_plane::DrawingPlane;
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::ids::Changed;
use crate::model::{Element, Id, Line, MAX_COORD, Model, Roof, TOL};
use crate::pick_walls::Roofs;
use crate::walls::Plane;

/// How the pattern on one slope of a roof lies.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlopePattern {
    /// The edge of the footprint the slope rises from, numbered as `gables` numbers them.
    pub edge: u32,
    /// Mm along that edge from its start, and up the slope from the eave. Either may be null: along, the project's zero; up, the eave.
    #[serde(default, skip_serializing_if = "is_default")]
    pub start: Start,
    /// Degrees counter-clockwise, as whoever looks at the slope sees it.
    #[serde(default, skip_serializing_if = "is_default")]
    pub angle: f64,
    /// How many times as big it is there, with the material's picture.
    #[serde(default, skip_serializing_if = "is_default")]
    pub scale: Scale,
}

fn is_default<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}

/// Why `r`'s patterns can't lie as they say, if they can't.
pub(crate) fn check(r: &Roof, who: &str) -> Result<(), String> {
    let n = r.edges().count();
    let mut seen = std::collections::BTreeSet::new();
    for p in &r.surface_patterns {
        if r.extrusion.is_some() || p.edge as usize >= n {
            return Err(format!(
                "{who}: `surface_patterns` names a slope by the edge of the footprint it rises from, and it has no edge {}",
                p.edge
            ));
        }
        if !seen.insert(p.edge) {
            return Err(format!("{who}: `surface_patterns` says twice how the pattern on the slope of edge {} lies", p.edge));
        }
        if ![p.start.0, p.start.1].into_iter().flatten().all(|x| x.is_finite() && x.abs() <= MAX_COORD) {
            return Err(format!("{who}: a slope's `start` is [along its edge, up from its eave], numbers within {MAX_COORD} mm"));
        }
        if !(p.angle.is_finite() && p.angle.abs() <= 360.0) {
            return Err(format!("{who}: a slope's `angle` is degrees between -360 and 360"));
        }
        p.scale.check(who, "scale")?;
    }
    Ok(())
}

/// A slope of a pitched roof, and how its pattern lies.
#[derive(Clone, Debug)]
pub struct Slope {
    /// The footprint's edges it rises from, by number: several where an edge is cut in two along one line.
    pub edges: Vec<usize>,
    /// Its top.
    pub top: Plane,
    /// How its pattern is told to lie; of its first edge, the default, where it isn't told.
    pub is: SlopePattern,
    /// Where that edge starts, and whether it runs to the right (1) or to the left (-1) of whoever looks at the slope.
    from: P2,
    way: f64,
}

/// Whether two planes are one, about `at`.
pub(crate) fn same_plane(a: &Plane, b: &Plane, at: P2) -> bool {
    (a.g - b.g).length() < 1e-6 && (a.at(at) - b.at(at)).abs() < 0.05
}

/// The slopes of `r`, those of one plane as one. None of a roof that isn't pitched by its footprint, or whose slopes can't be found.
pub fn slopes(m: &Model, r: &Roof) -> Vec<Slope> {
    let edges: Vec<(P2, P2)> = r.edges().collect();
    let mut out: Vec<Slope> = Vec::new();
    for (edge, (_, p)) in m.roof_faces_by_edge(r).unwrap_or_default() {
        let Some((a, b)) = edges.get(edge) else { continue };
        let top = Plane { z: p.z + m.roof_rise(r, &p), ..p };
        if top.g.length() < 1e-9 {
            continue;
        }
        if let Some(s) = out.iter_mut().find(|s| same_plane(&s.top, &top, *a)) {
            if !s.edges.contains(&edge) {
                s.edges.push(edge);
            }
            continue;
        }
        let is = SlopePattern { edge: edge as u32, start: Start::default(), angle: 0.0, scale: Scale::default() };
        out.push(Slope { edges: vec![edge], top, is, from: *a, way: if across(&top).dot(*b - *a) < 0.0 { -1.0 } else { 1.0 } });
    }
    for s in &mut out {
        s.edges.sort_unstable();
        let told = r.surface_patterns.iter().find(|p| s.edges.contains(&(p.edge as usize))).copied();
        let edge = told.map_or_else(|| s.edges.first().copied().unwrap_or(0), |p| p.edge as usize);
        s.is = told.unwrap_or(SlopePattern { edge: edge as u32, start: Start::default(), angle: 0.0, scale: Scale::default() });
        if let Some((a, b)) = edges.get(edge) {
            (s.from, s.way) = (*a, if across(&s.top).dot(*b - *a) < 0.0 { -1.0 } else { 1.0 });
        }
    }
    out
}

/// Level along the plane, to the right of whoever looks at it.
fn across(top: &Plane) -> P2 {
    let up = top.g.unit();
    P2(up.1, -up.0)
}

impl Slope {
    /// Where its pattern starts: across it from where its edge starts, to the right of whoever looks at it, and up it from its eave.
    pub fn lies(&self) -> P2 {
        let zero = -across(&self.top).dot(self.from);
        P2(self.is.start.0.map_or(zero, |along| self.way * along), self.is.start.1.unwrap_or(0.0))
    }

    /// Where its pattern starts, in the project's terms.
    pub fn starts(&self) -> [f64; 3] {
        self.point(self.lies())
    }

    /// `p`, a point of it, as a pattern's [`Start`] measures it.
    pub(crate) fn start_at(&self, p: [f64; 3]) -> Start {
        let (at, x, y) = self.axes();
        let on = |axis: [f64; 3]| (0..3).map(|i| (p[i] - at[i]) * axis[i]).sum::<f64>();
        let to = crate::commands::micron(P2(on(x) * self.way, on(y)));
        Start(Some(to.0), Some(to.1))
    }

    /// The point `q` of it, as [`Slope::lies`] measures, in the project's terms.
    fn point(&self, q: P2) -> [f64; 3] {
        let (at, x, y) = self.axes();
        std::array::from_fn(|i| at[i] + x[i] * q.0 + y[i] * q.1)
    }

    /// Where its edge starts, on its top; across it; and up it.
    fn axes(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let (x, up, rise) = (across(&self.top), self.top.g.unit(), self.top.g.length());
        let k = 1.0 / rise.hypot(1.0);
        ([self.from.0, self.from.1, self.top.at(self.from)], [x.0, x.1, 0.0], [up.0 * k, up.1 * k, rise * k])
    }

    /// What `plane` shows of it, where that is enough of it to see its pattern.
    fn shown(&self, plane: DrawingPlane) -> Option<Shown> {
        let (at, x, y) = self.axes();
        Shown::on(plane, at, x, y)
    }

    fn laid(&self) -> SidePattern {
        SidePattern { start: self.is.start, angle: self.is.angle, scale: self.is.scale, lock: None }
    }
}

/// What plan, section or elevation `view` draws on; without one, a plan.
fn plane_of(m: &Model, view: Option<Id>) -> Result<DrawingPlane, String> {
    match view {
        Some(view) => DrawingPlane::of(m, view).ok_or_else(|| "`view` is a plan, a section or an elevation".to_string()),
        None => Ok(DrawingPlane { origin: [0.0; 3], right: [1.0, 0.0, 0.0], up: [0.0, 1.0, 0.0] }),
    }
}

/// The slope of roof `id` that rises from `edge`.
pub fn of(m: &Model, id: Id, edge: u32) -> Result<Slope, String> {
    let Some(Element::Roof(_)) = m.elements.get(id) else { return Err(format!("{} is no roof", m.shown(id))) };
    m.roof_slopes_kept(id).iter().find(|s| s.edges.contains(&(edge as usize))).cloned().ok_or_else(|| {
        format!("roof {id} has no slope that rises from edge {edge}: only a pitched roof by footprint has slopes whose patterns are laid")
    })
}

/// How far toward whoever looks at `plane` the point `p` is.
fn toward(plane: DrawingPlane, p: [f64; 3]) -> f64 {
    let (u, v) = (plane.right, plane.up);
    let back = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    (0..3).map(|i| p[i] * back[i]).sum()
}

/// How far that way a view on `plane` sees: a section as far as its line, a plan all of it from above.
fn nearest_seen(plane: DrawingPlane) -> f64 {
    if plane.up[2] == 1.0 { toward(plane, plane.origin) + TOL } else { f64::INFINITY }
}

/// [`of`], as `view` shows it.
fn seen(m: &Model, view: Option<Id>, id: Id, edge: u32) -> Result<(Slope, Shown), String> {
    let slope = of(m, id, edge)?;
    let plane = plane_of(m, view)?;
    let shown = slope.shown(plane).ok_or_else(|| {
        format!("the slope of edge {edge} of roof {id} faces away from this view, or nearly, which shows none of its pattern")
    })?;
    // A section shows none of what is behind whoever looks.
    let limit = nearest_seen(plane);
    let behind = |(ring, _, top): &(Vec<P2>, Plane, Plane)| {
        !ring.first().is_some_and(|q| same_plane(&slope.top, top, *q)) || top.lift(ring).into_iter().all(|p| toward(plane, p) > limit)
    };
    if limit.is_finite() && m.roof_prisms_kept(id).iter().all(behind) {
        return Err(format!("the slope of edge {edge} of roof {id} is behind this view's line, and none of it shows"));
    }
    Ok((slope, shown))
}

/// The slope of roof `id` that `view` (without one, a plan) shows at its point `at`, by its edge: of several, the nearest to whoever looks.
pub fn at(m: &Model, view: Option<Id>, id: Id, at: P2) -> Option<u32> {
    let plane = plane_of(m, view).ok()?;
    let limit = nearest_seen(plane);
    let slopes: Vec<(Slope, Shown)> =
        m.roof_slopes_kept(id).iter().filter_map(|s| s.shown(plane).map(|shown| (s.clone(), shown))).collect();
    let mut best: Option<(f64, u32)> = None;
    for (ring, _, top) in m.roof_prisms_kept(id).iter() {
        let Some(first) = ring.first() else { continue };
        let Some((slope, shown)) = slopes.iter().find(|(s, _)| same_plane(&s.top, top, *first)) else { continue };
        let there: Vec<P2> = top.lift(ring).into_iter().map(|p| plane.project(p)).collect();
        let depth = toward(plane, slope.point(shown.on_side(at)));
        if geom::contains(&there, at) && depth <= limit && best.is_none_or(|(d, _)| depth > d) {
            best = Some((depth, slope.is.edge));
        }
    }
    best.map(|(_, edge)| edge)
}

/// What `view` (without one, a plan) shows of the slope of `edge` of roof `id`: its pieces, each as a ring of the view's points. What a
/// front end lights, moves and turns the lines of that slope alone by.
pub fn outline(m: &Model, view: Option<Id>, id: Id, edge: u32) -> Vec<Vec<P2>> {
    let (Ok((slope, _)), Ok(plane)) = (seen(m, view, id, edge), plane_of(m, view)) else { return Vec::new() };
    (m.roof_prisms_kept(id).iter())
        .filter(|(ring, _, top)| ring.first().is_some_and(|q| same_plane(&slope.top, top, *q)))
        .map(|(ring, _, top)| top.lift(ring).into_iter().map(|p| plane.project(p)).collect())
        .collect()
}

/// The edge of a slope of roof `id` (its ridge, a hip, a valley, a rake or its eave) that `view` (without one, a plan) shows nearest its
/// point `at`, within `near` mm: a line Align takes as a reference.
pub fn edge_at(m: &Model, view: Option<Id>, id: Id, at: P2, near: f64) -> Option<Line> {
    let plane = plane_of(m, view).ok()?;
    let slopes: Vec<Slope> = m.roof_slopes_kept(id).iter().filter(|s| s.shown(plane).is_some()).cloned().collect();
    let prisms = m.roof_prisms_kept(id);
    let mut best: Option<(f64, Line)> = None;
    for (ring, _, top) in prisms.iter() {
        if !ring.first().is_some_and(|q| slopes.iter().any(|s| same_plane(&s.top, top, *q))) {
            continue;
        }
        let there: Vec<P2> = top.lift(ring).into_iter().map(|p| plane.project(p)).collect();
        for (i, a) in ring.iter().enumerate() {
            let j = (i + 1) % ring.len();
            let (Some(b), Some(p), Some(q)) = (ring.get(j), there.get(i), there.get(j)) else { continue };
            let away = geom::dist_to_segment(at, *p, *q);
            if p.dist(*q) < TOL || away > near || best.is_some_and(|(d, _)| away >= d) {
                continue;
            }
            // A slope is cut in pieces: where two of them meet is no edge of it.
            let (c, out) = ((*a + *b) * 0.5, (*b - *a).unit().perp());
            let on = |q: P2| prisms.iter().any(|(ring, _, t)| same_plane(t, top, q) && geom::contains(ring, q));
            if !(on(c + out) && on(c - out)) {
                best = Some((away, (*p, *q)));
            }
        }
    }
    best.map(|(_, line)| line)
}

/// `slope`'s pattern as `now` has it.
fn told(slope: &Slope, now: SidePattern) -> SlopePattern {
    SlopePattern { edge: slope.is.edge, start: now.start, angle: now.angle, scale: now.scale }
}

/// How the pattern on the slope of `edge` of roof `id` lies once its line `line` lies on the line `to`, both as `view` (without one, a
/// plan) shows them: the whole pattern turned the short way where they don't run the same way, then moved across.
pub fn align(m: &Model, view: Option<Id>, id: Id, edge: u32, line: Line, to: Line) -> Result<SlopePattern, String> {
    let (slope, shown) = seen(m, view, id, edge)?;
    if ![line.0, line.1, to.0, to.1].iter().all(|p| p.is_finite()) || line.0.dist(line.1) < TOL || to.0.dist(to.1) < TOL {
        return Err("a line of no length, or no number, can't be lined up".into());
    }
    Ok(told(&slope, shown.aligned(slope.laid(), slope.lies(), slope.way, line, to)))
}

/// The pattern on that slope turned `by` degrees counter-clockwise about the point `about`, both as `view` shows them.
pub fn turned(m: &Model, view: Option<Id>, id: Id, edge: u32, about: P2, by: f64) -> Result<SlopePattern, String> {
    let (slope, shown) = seen(m, view, id, edge)?;
    Ok(told(&slope, shown.turned(slope.laid(), slope.lies(), slope.way, about, by)))
}

/// The pattern on that slope moved `by` mm, as `view` shows it.
pub fn moved(m: &Model, view: Option<Id>, id: Id, edge: u32, by: P2) -> Result<SlopePattern, String> {
    let (slope, shown) = seen(m, view, id, edge)?;
    Ok(told(&slope, shown.moved(slope.laid(), slope.lies(), slope.way, by)))
}

/// `given`, the `surface_patterns` a command gives roof `r`, over what it says already: a slope not named keeps its own, and of one named,
/// what isn't given stays, a null goes back to the default. As it is where it is no list of slopes, for the reader to refuse; empty, all
/// go back.
pub(crate) fn given(m: &Model, r: &Roof, given: &Value) -> Value {
    let named = |p: &Value| p["edge"].as_u64().and_then(|k| usize::try_from(k).ok());
    let Some(list) = given.as_array().filter(|l| !l.is_empty() && l.iter().all(|p| named(p).is_some())) else { return given.clone() };
    let slopes = slopes(m, r);
    let of = |k: usize| slopes.iter().find(|s| s.edges.contains(&k)).map_or_else(|| vec![k], |s| s.edges.clone());
    let known = |k: usize| slopes.iter().any(|s| s.edges.contains(&k));
    let said: Vec<(Vec<usize>, &Value)> = list.iter().filter_map(|p| Some((of(named(p)?), p))).collect();
    let mut out: Vec<Value> =
        r.surface_patterns.iter().filter(|p| !said.iter().any(|(own, _)| own.contains(&(p.edge as usize)))).map(|p| json!(p)).collect();
    for (own, p) in &said {
        let was = r.surface_patterns.iter().find(|p| own.contains(&(p.edge as usize)));
        let mut now = was.map_or_else(|| json!({}), |was| json!(was));
        crate::commands::merge(&mut now, p);
        // One back at the default isn't kept; one said twice, or of no slope, is for `check` and `keep` to refuse.
        let bare = now.as_object().is_some_and(|o| o.len() == 1) && own.iter().all(|k| known(*k));
        if !bare || said.iter().filter(|(other, _)| other == own).count() > 1 {
            out.push(now);
        }
    }
    Value::Array(out)
}

/// `to` told of the slope it names, in place of what roof `r` told of it by any of its `edges`.
pub(crate) fn put(r: &mut Roof, edges: &[usize], to: SlopePattern) {
    r.surface_patterns.retain(|p| !edges.contains(&(p.edge as usize)));
    if to.start != Start::default() || to.angle != 0.0 || !to.scale.is_one() {
        r.surface_patterns.push(to);
        r.surface_patterns.sort_by_key(|p| p.edge);
    }
}

/// Of the mirror image of a roof, whose edges keep their numbers and run the other way round it: what climbed to the right on a slope
/// climbs to the left. How far along its edge it starts goes with the edge.
pub(crate) fn mirrored(all: &mut [SlopePattern]) {
    all.iter_mut().for_each(|p| p.angle = 0.0 - p.angle);
}

/// Which slope of roof `id`, `now`, by edge, that of edge `k` of `old` is: none where it is gone. `followed`, the roofs that followed
/// their walls in this command.
fn follow(id: Id, (old, now): (&Roof, &Roof), slopes: &[Slope], k: u32, redrawn: bool, followed: &Roofs) -> Option<usize> {
    let kept = !followed.contains_key(&id) && old.boundary == now.boundary && old.courtyards == now.courtyards;
    let on = if kept { vec![k as usize] } else { crate::pick_walls::edges_now(followed, id, (old, now), k as usize, redrawn) };
    on.into_iter().find(|n| slopes.iter().any(|s| s.edges.contains(n)))
}

/// After a command: the patterns of each roof it changed kept to their slopes, by the numbers their edges have now, and where they
/// were on the building when its outline was given again. One whose slope is gone (made a gable, the roof made flat) goes.
pub(crate) fn keep(s: &mut Session, before: &Model, redrawn: bool, followed: &Roofs) -> Result<(), String> {
    let Changed::Ids(ids) = s.model.elements.changed_since(&before.elements) else { return Ok(()) };
    let mut set: Vec<(Id, Vec<SlopePattern>)> = Vec::new();
    for id in ids {
        let Some(Element::Roof(now)) = s.model.elements.get(id) else { continue };
        if now.surface_patterns.is_empty() {
            continue;
        }
        let slopes = slopes(&s.model, now);
        let (old, told) = match before.elements.get(id) {
            Some(Element::Roof(old)) if old.surface_patterns == now.surface_patterns => (old, false),
            // Told by this command itself, they are numbered as it left the roof: as it is now, or as it was before it followed
            // its walls.
            _ => (followed.get(&id).map_or(now, |(then, _)| then), true),
        };
        let given = redrawn || old.edges().count() != now.edges().count();
        let mut kept: Vec<SlopePattern> = Vec::new();
        for p in &now.surface_patterns {
            let Some(n) = follow(id, (old, now), &slopes, p.edge, redrawn, followed) else {
                if told && before.elements.get(id).is_some() {
                    return Err(format!(
                        "roof {id}: `surface_patterns` names a slope by the edge it rises from, and none rises from edge {}",
                        p.edge
                    ));
                }
                continue;
            };
            let mut to = SlopePattern { edge: n as u32, ..*p };
            if let (true, Some(along), Some((a, b)), Some((c, d))) =
                (given, p.start.0, old.edges().nth(p.edge as usize), now.edges().nth(n))
            {
                let there = a + (b - a).unit() * along;
                to.start.0 = Some(crate::commands::micron(P2((there - c).dot((d - c).unit()), 0.0)).0);
            }
            // Two edges may now be one; the command itself saying one twice is for `check` to refuse.
            if told || !kept.iter().any(|q| q.edge == to.edge) {
                kept.push(to);
            }
        }
        kept.sort_by_key(|p| p.edge);
        if kept != now.surface_patterns {
            set.push((id, kept));
        }
    }
    for (id, kept) in set {
        if let Some(Element::Roof(r)) = s.model_mut().elements.get_mut(id) {
            r.surface_patterns = kept;
        }
    }
    Ok(())
}

/// `v`, a command's reply, saying which slopes lost how their patterns lay, for being gone: `patterns_dropped`, `{id, edge}`, the edge
/// numbered as it was.
pub(crate) fn say_dropped(mut v: Value, m: &Model, before: &Model, redrawn: bool, followed: &Roofs) -> Value {
    let Changed::Ids(ids) = m.elements.changed_since(&before.elements) else { return v };
    let mut out = Vec::new();
    for id in ids {
        let (Some(Element::Roof(old)), Some(Element::Roof(now))) = (before.elements.get(id), m.elements.get(id)) else { continue };
        if old.surface_patterns.len() <= now.surface_patterns.len() {
            continue;
        }
        let slopes = slopes(m, now);
        let gone = old.surface_patterns.iter().filter(|p| follow(id, (old, now), &slopes, p.edge, redrawn, followed).is_none());
        out.extend(gone.map(|p| json!({"id": id, "edge": p.edge})));
    }
    if let (false, Some(o)) = (out.is_empty(), v.as_object_mut()) {
        o.insert("patterns_dropped".into(), json!(out));
    }
    v
}

#[cfg(test)]
mod tests;
