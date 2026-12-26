//! Picking a dormer cut, for the Dormer Cut tool of any front end: the main roof and the dormer's, then each side of the hole
//! (a face of a wall, a line the two roofs meet in, an edge of the main roof). What a click at a point of a plan or a pixel of a
//! 3D view would take ([`Picking::aim_plan`], [`Picking::aim_3d`]), what the picks make so far, and the command they come to. The
//! hole is worked out when a pick or the model changes, never as the cursor moves.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{Along, CutEdge, CutWall, DormerCut, Hole, MAX_OFFSET, edge_line, face_strip, lifted, meeting_lines, on_top, solve, valleys};
use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, Roof, TOL};
use crate::view3d::Camera;
use crate::walls::{self, Axis};

/// A line in 3D, corner by corner.
pub type Polyline = Vec<[f64; 3]>;

/// How near a hole's side lies to a line the roofs meet in to be along it, mm.
const ON_LINE: f64 = 1.0;
/// Over a wall, a line takes the click only within this part of the reach it has elsewhere.
const OVER_WALL: f64 = 0.5;

/// What a click would take.
#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    Roof(Guid),
    Wall(CutWall),
    /// One of the lines the roofs meet in, by its place in [`Picking::lines`].
    Meeting(usize),
    Edge(CutEdge),
}

/// How the next wall or edge is taken: at the core rather than the finish, `offset` past it, and `flip`, on the side of the
/// wall away from the cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct How {
    pub core: bool,
    pub offset: f64,
    pub flip: bool,
}

/// The picks of a dormer cut so far.
#[derive(Clone, Debug, Default)]
pub struct Picking {
    /// The cut picked again; none, a new one.
    pub editing: Option<Guid>,
    pub roof: Option<Guid>,
    pub dormer: Option<Guid>,
    pub walls: Vec<CutWall>,
    pub edges: Vec<CutEdge>,
    /// The lines the roofs meet in that are picked, by their place in `lines`.
    pub meeting: BTreeSet<usize>,
    /// The lines the roofs meet in, on the main roof's top.
    pub lines: Vec<Vec<[f64; 3]>>,
    /// The valley that shows by each of `lines`, a roof's thickness out from it: a click on it takes the line too.
    pub valleys: Vec<Vec<[f64; 3]>>,
    /// The main roof's edges the hole could run out through, each as it lies on the roof's top.
    pub reachable: Vec<(usize, Vec<[f64; 3]>)>,
    hole: Option<Result<Hole, String>>,
    /// Where each pick lies and the hole's outline, on the main roof's top: kept, as a view draws them every frame.
    lit: Vec<Vec<[f64; 3]>>,
    outline: Vec<Vec<[f64; 3]>>,
    /// The footprints of the roofs picked, each on its own top.
    footprints: Vec<Vec<[f64; 3]>>,
}

fn roof(m: &Model, g: Guid) -> Option<&Roof> {
    match m.elements.get(g) {
        Some(Element::Roof(r)) => Some(r),
        _ => None,
    }
}

fn near_line(q: P2, line: &[[f64; 3]]) -> f64 {
    line.windows(2)
        .filter_map(|w| Some(geom::dist_to_segment(q, P2(w.first()?[0], w.first()?[1]), P2(w.get(1)?[0], w.get(1)?[1]))))
        .fold(f64::MAX, f64::min)
}

impl Picking {
    /// The picks of cut `id`, to go on from.
    pub fn of(m: &Model, id: Id) -> Option<Picking> {
        let Some(Element::DormerCut(c)) = m.elements.get(id) else { return None };
        let mut p = Picking {
            editing: Some(m.guid(id)),
            roof: Some(c.roof),
            dormer: Some(c.dormer),
            walls: c.walls.clone(),
            edges: c.edges.clone(),
            ..Default::default()
        };
        p.set_roofs(m);
        p.meeting = (0..p.lines.len()).collect();
        p.solve(m);
        Some(p)
    }

    fn cut(&self) -> Option<DormerCut> {
        Some(DormerCut {
            roof: self.roof?,
            dormer: self.dormer?,
            walls: self.walls.clone(),
            edges: self.edges.clone(),
            outline: Vec::new(),
        })
    }

    /// Whether both roofs are picked: what's left is the sides.
    pub fn has_roofs(&self) -> bool {
        self.roof.is_some() && self.dormer.is_some()
    }

    /// Whether anything is picked.
    pub fn is_empty(&self) -> bool {
        self.roof.is_none()
    }

    fn set_roofs(&mut self, m: &Model) {
        (self.lines, self.valleys, self.reachable) = (Vec::new(), Vec::new(), Vec::new());
        let (Some(host), Some(dormer)) = (self.roof, self.dormer) else { return };
        self.lines = meeting_lines(m, host, dormer);
        self.valleys = valleys(m, host, dormer, &self.lines);
        let (Some(h), Some(d)) = (roof(m, host), roof(m, dormer)) else { return };
        if h.extrusion.is_some() {
            return;
        }
        // Only an edge the dormer stands by is worth trying.
        let near = geom::ring_box(&d.boundary, MAX_OFFSET);
        self.reachable = h
            .edges()
            .enumerate()
            .filter(|(_, (a, b))| {
                let e = geom::ring_box(&[*a, *b], 0.0);
                e[0] <= near[2] && e[2] >= near[0] && e[1] <= near[3] && e[3] >= near[1]
            })
            .map(|(k, _)| k)
            .filter(|k| {
                let edges = vec![CutEdge { edge: *k, offset: 0.0 }];
                let cut = DormerCut { roof: host, dormer, edges, ..Default::default() };
                solve(m, &cut).is_ok_and(|h| h.sides.iter().any(|(_, _, a)| *a == Along::Edge(*k)))
            })
            .map(|k| (k, strip(m, host, &[], &Aim::Edge(CutEdge { edge: k, offset: 0.0 }))))
            .collect();
    }

    fn solve(&mut self, m: &Model) {
        self.hole = self.cut().map(|c| solve(m, &c));
        self.light(m);
    }

    fn light(&mut self, m: &Model) {
        self.footprints = [self.roof, self.dormer].into_iter().flatten().flat_map(|g| footprint(m, g)).collect();
        self.lit = self.picked().iter().map(|a| self.strip(m, a)).filter(|l| l.len() > 1).collect();
        self.outline = match (&self.hole, self.roof) {
            (Some(Ok(h)), Some(g)) if self.closed() => on_top(m, g, &h.rings),
            _ => Vec::new(),
        };
    }

    /// Worked out again for a model that changed under the picks (an undo, a wall moved): what is gone from it leaves them.
    pub fn refresh(&mut self, m: &Model) {
        if self.editing.is_some_and(|g| !m.elements.contains_key(g)) {
            self.editing = None;
        }
        if self.roof.is_some_and(|g| roof(m, g).is_none()) {
            *self = Picking::default();
        }
        if self.dormer.is_some_and(|g| roof(m, g).is_none()) {
            *self = Picking { roof: self.roof, ..Default::default() };
        }
        let was = std::mem::take(&mut self.lines);
        self.walls.retain(|w| m.wall(w.wall).is_some());
        self.set_roofs(m);
        if self.lines.len() != was.len() {
            self.meeting.clear();
        }
        let edges = self.roof.and_then(|g| roof(m, g)).map_or(0, |r| r.edges().count());
        self.edges.retain(|e| e.edge < edges);
        self.solve(m);
    }

    /// Takes `aim`: a roof as the next one wanted; a side added, taken out where it is picked as it is already, or moved to the
    /// face, the core or the offset it is picked with now.
    pub fn click(&mut self, m: &Model, aim: &Aim) -> Result<(), String> {
        match aim {
            Aim::Roof(g) => return self.click_roof(m, *g),
            Aim::Meeting(i) => {
                if !self.meeting.remove(i) && *i < self.lines.len() {
                    self.meeting.insert(*i);
                }
                self.light(m);
                return Ok(());
            }
            Aim::Wall(w) => match self.walls.iter().position(|x| x.wall == w.wall) {
                Some(i) if self.walls.get(i) == Some(w) => {
                    self.walls.remove(i);
                }
                Some(i) => {
                    if let Some(x) = self.walls.get_mut(i) {
                        *x = w.clone();
                    }
                }
                None if self.walls.len() < super::MAX_WALLS => self.walls.push(w.clone()),
                None => return Err(format!("a cut stops at {} walls at most", super::MAX_WALLS)),
            },
            Aim::Edge(e) => match self.edges.iter().position(|x| x.edge == e.edge) {
                Some(i) if self.edges.get(i) == Some(e) => {
                    self.edges.remove(i);
                }
                Some(i) => {
                    if let Some(x) = self.edges.get_mut(i) {
                        *x = e.clone();
                    }
                }
                None => self.edges.push(e.clone()),
            },
        }
        self.solve(m);
        match &self.hole {
            Some(Err(why)) => Err(why.clone()),
            _ => Ok(()),
        }
    }

    fn click_roof(&mut self, m: &Model, g: Guid) -> Result<(), String> {
        match (self.roof, self.dormer) {
            (None, _) => {
                self.roof = Some(g);
                self.light(m);
            }
            // The main roof again: let go of.
            (Some(r), None) if r == g => *self = Picking::default(),
            (Some(r), None) => {
                // The dormer's roof clicked first is the same pick the other way round.
                let pair = |roof, dormer| solve(m, &DormerCut { roof, dormer, ..Default::default() });
                let (straight, area) = (pair(r, g), |g| roof(m, g).map_or(0.0, |r| geom::area(&r.boundary).abs()));
                let (host, dormer) = match (&straight, pair(g, r)) {
                    (Ok(_), Ok(_)) if area(g) > area(r) => (g, r),
                    (Err(_), Ok(_)) => (g, r),
                    (Ok(_), _) => (r, g),
                    (Err(why), Err(_)) => return Err(why.clone()),
                };
                (self.roof, self.dormer) = (Some(host), Some(dormer));
                self.set_roofs(m);
                self.solve(m);
            }
            _ => {}
        }
        Ok(())
    }

    /// The last pick let go of, for Backspace.
    pub fn step_back(&mut self, m: &Model) {
        if self.edges.pop().is_none() && self.meeting.pop_last().is_none() && self.walls.pop().is_none() {
            if self.dormer.take().is_none() {
                self.roof = None;
            }
            self.set_roofs(m);
        }
        self.solve(m);
    }

    /// The sides nothing picked bounds yet, and why each is open. A line the roofs meet in is one of them until it is picked.
    pub fn open_sides(&self) -> Vec<(P2, P2, Along)> {
        let Some(Ok(hole)) = &self.hole else { return Vec::new() };
        let picked = |q: P2| self.lines.iter().enumerate().any(|(i, l)| self.meeting.contains(&i) && near_line(q, l) <= ON_LINE);
        hole.sides.iter().copied().filter(|(a, b, along)| along.open() || (*along == Along::Meeting && !picked((*a + *b) * 0.5))).collect()
    }

    /// Whether the picks close a shape: the hole can be cut.
    pub fn closed(&self) -> bool {
        !self.walls.is_empty() && matches!(&self.hole, Some(Ok(_))) && self.open_sides().is_empty()
    }

    /// Why the picks make no hole, as the last click left them.
    pub fn trouble(&self) -> Option<&str> {
        match &self.hole {
            Some(Err(e)) => Some(e),
            _ => None,
        }
    }

    /// The hole's outline on the main roof's top, once the picks close it.
    pub fn outline(&self) -> &[Vec<[f64; 3]>] {
        &self.outline
    }

    /// The footprints of the roofs picked, each on its own top.
    pub fn footprints(&self) -> &[Vec<[f64; 3]>] {
        &self.footprints
    }

    /// Where the picks so far lie, on the main roof's top.
    pub fn lit(&self) -> &[Vec<[f64; 3]>] {
        &self.lit
    }

    /// Where a pick lies, on the main roof's top: a wall's face along the wall, a line the roofs meet in, a roof's edge.
    pub fn strip(&self, m: &Model, aim: &Aim) -> Vec<[f64; 3]> {
        let Some(g) = self.roof else { return Vec::new() };
        strip(m, g, &self.lines, aim)
    }

    /// The run `points` in plan, on the main roof's top.
    pub fn lift(&self, m: &Model, points: &[P2]) -> Vec<[f64; 3]> {
        self.roof.map(|g| lifted(m, g, points)).unwrap_or_default()
    }

    /// The picks so far, as aims: what a view keeps lit.
    pub fn picked(&self) -> Vec<Aim> {
        let walls = self.walls.iter().cloned().map(Aim::Wall);
        walls.chain(self.meeting.iter().map(|i| Aim::Meeting(*i))).chain(self.edges.iter().cloned().map(Aim::Edge)).collect()
    }

    /// What `dormer_cut` is given to make the cut, or to change the one picked again.
    pub fn params(&self, m: &Model) -> Option<Value> {
        let walls: Vec<Value> = self.walls.iter().map(|w| json!({"wall": m.shown(w.wall), "face": w.face, "offset": w.offset})).collect();
        let edges: Vec<Value> = self.edges.iter().map(|e| json!({"edge": e.edge, "offset": e.offset})).collect();
        let mut p = json!({"roof": m.shown(self.roof?), "dormer": m.shown(self.dormer?), "walls": walls, "edges": edges});
        if let Some(g) = self.editing {
            p["id"] = json!(m.shown(g));
        }
        Some(p)
    }

    /// The roof a click takes where roofs `under` (with how high each stands there) lie under the cursor: the larger as the main
    /// roof, then the higher of the others.
    fn aim_roof(&self, m: &Model, under: &[(Id, f64)]) -> Option<Aim> {
        let area = |id: Id| match m.elements.get(id) {
            Some(Element::Roof(r)) => geom::area(&r.boundary).abs(),
            _ => 0.0,
        };
        let best = match self.roof {
            None => under.iter().max_by(|a, b| area(a.0).total_cmp(&area(b.0))),
            Some(g) => {
                let others = under.iter().filter(|(id, _)| m.guid(*id) != g);
                others.max_by(|a, b| a.1.total_cmp(&b.1)).or_else(|| under.first())
            }
        };
        best.map(|(id, _)| Aim::Roof(m.guid(*id)))
    }

    /// The face of wall `id` a click at `at` takes: the side the cursor is on, and exactly on its centre line the inside.
    fn aim_wall(&self, m: &Model, id: Id, at: P2, how: How) -> Option<Aim> {
        let w = m.wall(id)?;
        let middle = match &self.hole {
            Some(Ok(h)) => h.rings.first().map(|r| geom::centroid(r)),
            _ => None,
        }
        .or_else(|| self.dormer.and_then(|g| roof(m, g)).map(|r| geom::centroid(&r.boundary)))?;
        let inside = Axis::of(w).project(middle).1 > walls::centre(m, w);
        let core = how.core && walls::core_faces(m, w).is_some();
        let face = walls::picked_face(m, w, at, inside, core, how.flip);
        Some(Aim::Wall(CutWall { wall: m.guid(id), face, offset: how.offset }))
    }

    /// The nearest of the lines the roofs meet in and the edges the hole can run out through, by `gap` (how far off each is).
    fn aim_line(&self, within: f64, how: How, gap: &dyn Fn(&[[f64; 3]]) -> f64) -> Option<Aim> {
        let valley = |i: usize| self.valleys.get(i).filter(|v| v.len() > 1).map_or(f64::MAX, |v| gap(v));
        let lines = self.lines.iter().enumerate().map(|(i, l)| (gap(l).min(valley(i)), Aim::Meeting(i)));
        let edge = |k: usize| Aim::Edge(CutEdge { edge: k, offset: how.offset.clamp(0.0, MAX_OFFSET) });
        let edges = self.reachable.iter().map(|(k, l)| (gap(l), edge(*k)));
        lines.chain(edges).filter(|(g, _)| *g <= within).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, a)| a)
    }

    /// What a click at `at` in a plan of `level` takes: `wall` the wall drawn under the cursor, `within` how near a line is, mm.
    pub fn aim_plan(&self, m: &Model, level: Id, at: P2, wall: Option<Id>, within: f64, how: How) -> Option<Aim> {
        if !self.has_roofs() {
            let above = m.level_above(level);
            let shown = |id: &Id| matches!(m.elements.get(*id), Some(Element::Roof(r)) if m.same(r.level, level) || above.is_some_and(|a| m.same(r.level, a)));
            let under: Vec<(Id, f64)> = crate::view3d::tops_at(m, at).into_iter().filter(|(id, _)| shown(id)).collect();
            return self.aim_roof(m, &under);
        }
        let within = if wall.is_some() { within * OVER_WALL } else { within };
        self.aim_line(within, how, &|l| near_line(at, l)).or_else(|| self.aim_wall(m, wall?, at, how))
    }

    /// What a click at pixel `at` of a 3D view seen by `cam` takes: `hit` the element under the cursor and the point of it,
    /// `within` how near a line is, in pixels.
    pub fn aim_3d(&self, m: &Model, cam: &Camera, at: (f64, f64), hit: Option<(Id, [f64; 3])>, within: f64, how: How) -> Option<Aim> {
        let on = hit.and_then(|(id, q)| Some((id, q, m.elements.get(id)?)));
        if !self.has_roofs() {
            let (id, q, Element::Roof(_)) = on? else { return None };
            return self.aim_roof(m, &[(id, q[2])]);
        }
        let wall = on.filter(|(.., e)| matches!(e, Element::Wall(_))).map(|(id, q, _)| (id, P2(q[0], q[1])));
        let gap = |line: &[[f64; 3]]| {
            let seen: Vec<[f64; 3]> = line
                .iter()
                .map(|q| cam.project(*q))
                .filter(|q| q.0.is_finite() && q.1.is_finite() && q.2.is_finite())
                .map(|q| [q.0, q.1, 0.0])
                .collect();
            if seen.len() == line.len() { near_line(P2(at.0, at.1), &seen) } else { f64::MAX }
        };
        let within = if wall.is_some() { within * OVER_WALL } else { within };
        self.aim_line(within, how, &gap).or_else(|| wall.and_then(|(id, q)| self.aim_wall(m, id, q, how)))
    }
}

/// Roof `g`'s footprint on its top: what a view lights as the roof is picked.
pub fn footprint(m: &Model, g: Guid) -> Option<Vec<[f64; 3]>> {
    on_top(m, g, std::slice::from_ref(&roof(m, g)?.boundary)).pop().filter(|r| r.len() > 2)
}

fn strip(m: &Model, host: Guid, lines: &[Vec<[f64; 3]>], aim: &Aim) -> Vec<[f64; 3]> {
    match aim {
        Aim::Roof(_) => Vec::new(),
        Aim::Meeting(i) => lines.get(*i).cloned().unwrap_or_default(),
        Aim::Wall(w) => lifted(m, host, &face_strip(m, w)),
        Aim::Edge(e) => {
            let Some((a, b)) = roof(m, host).and_then(|r| edge_line(r, e.edge)).filter(|(a, b)| a.dist(*b) > TOL) else {
                return Vec::new();
            };
            let inward = (b - a).unit().perp() * e.offset;
            lifted(m, host, &[a + inward, b + inward])
        }
    }
}

/// What a selected cut shows: its hole's outline on the main roof's top, and where each side it was picked with lies.
pub fn shown(m: &Model, c: &DormerCut) -> (Vec<Polyline>, Vec<Polyline>) {
    let sides = c.walls.iter().cloned().map(Aim::Wall).chain(c.edges.iter().cloned().map(Aim::Edge));
    (on_top(m, c.roof, &c.outline), sides.map(|a| strip(m, c.roof, &[], &a)).filter(|l| l.len() > 1).collect())
}

/// The cut whose outline shows under pixel `at` of a 3D view: within `within` pixels of it, where the surface under the cursor
/// (`hit`) is by it and not in front of it.
pub fn cut_at(m: &Model, cam: &Camera, at: (f64, f64), hit: [f64; 3], within: f64) -> Option<Id> {
    /// How far the surface may stand off the outline, mm: a wall's thickness, a roof's.
    const BY: f64 = 400.0;
    let mut best: Option<(f64, Id)> = None;
    for id in m.rare(super::CATEGORY) {
        let Some(Element::DormerCut(c)) = m.elements.get(id) else { continue };
        for ring in on_top(m, c.roof, &c.outline) {
            for (i, a) in ring.iter().enumerate() {
                let Some(b) = ring.get((i + 1) % ring.len()) else { continue };
                let (p, q) = (cam.project(*a), cam.project(*b));
                if ![p.0, p.1, p.2, q.0, q.1, q.2].iter().all(|v| v.is_finite()) {
                    continue;
                }
                let gap = geom::dist_to_segment(P2(at.0, at.1), P2(p.0, p.1), P2(q.0, q.1));
                if gap <= within && from_line(hit, *a, *b) <= BY && best.is_none_or(|(g, _)| gap < g) {
                    best = Some((gap, id));
                }
            }
        }
    }
    best.map(|(_, id)| id)
}

fn from_line(q: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let sub = |x: [f64; 3], y: [f64; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (d, v) = (sub(b, a), sub(q, a));
    let t = if dot(d, d) > 0.0 { (dot(v, d) / dot(d, d)).clamp(0.0, 1.0) } else { 0.0 };
    let off = sub(v, [d[0] * t, d[1] * t, d[2] * t]);
    dot(off, off).sqrt()
}
