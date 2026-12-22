//! Auto-routing's search (R-8): A* on a grid of cells round where a route starts and ends, its state a cell and the way
//! it was entered, so bends are counted. Obstacles are the solids of what may not be crossed, each grown by half the run's
//! size and the clearance (plain A* treats a run as a point) and by half a cell more, so a route from cell centre to cell
//! centre keeps that clearance however it passes. Walls (and floors, when allowed) are crossed at a cost. The result is a
//! polyline from the start's exact point to the goal's, its legs along the axes (or plan diagonals, where 45° is allowed),
//! which `route` and `generate_layout` build with the chain code, the solver fitting the bends.
//!
//! Nothing here is a code value: the costs shape the search and come from no standard ([`Costs`]).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::geom::P2;
use crate::model::{Element, Id, Model};
use crate::view3d::P3;

/// The most cells a search may cover.
pub const MAX_ROUTE_CELLS: usize = 4_000_000;
/// The most states one search takes off its queue: a bound on its time whatever the space holds.
pub const MAX_EXPANSIONS: usize = 6_000_000;
/// How far the space reaches past where the route starts and ends, each way (mm).
pub const GROW: f64 = 3000.0;
/// The smallest cell (mm).
pub const MIN_CELL: f64 = 50.0;
/// The most obstacles a search takes in.
pub const MAX_OBSTACLES: usize = 200_000;
/// The most points of the polylines one search may end on (a growing tree's).
pub const MAX_GOAL_POINTS: usize = 100_000;

/// The search's weights, each in millimetres of run it is worth. They shape the search and come from no standard: a user
/// changes them per route (`route {costs}`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Costs {
    /// Each bend.
    pub bend: f64,
    /// Each millimetre up or down, on top of its length.
    pub rise: f64,
    /// Each wall (or floor) crossed.
    pub wall: f64,
    /// Each millimetre outside the elevation band, on top of its length.
    pub band: f64,
}

impl Default for Costs {
    /// A bend is worth 300 mm of run, a rise half again its length, a wall crossed a metre, and a millimetre outside the
    /// band ten.
    fn default() -> Self {
        Costs { bend: 300.0, rise: 0.5, wall: 1000.0, band: 10.0 }
    }
}

/// Where a cell is: free, inside an obstacle, in a wall or a floor (crossed at a cost).
const BLOCK: u8 = 1;
const WALL: u8 = 2;

/// What an obstacle does to a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Never crossed.
    Block,
    /// Crossed at a cost, each crossing counted.
    Cross,
}

/// An obstacle's shape: a ring in plan from one height to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub ring: Vec<P2>,
    pub lo: f64,
    pub hi: f64,
}

/// What a search is asked.
#[derive(Clone, Debug)]
pub struct Ask {
    pub from: P3,
    /// The way out of where it starts (a connector's), if any: its first move doesn't go back into it, and a move another
    /// way is a bend.
    pub out: Option<P3>,
    pub goal: Goal,
    /// Half the run's size and its clearance, mm: what obstacles are grown by.
    pub reach: f64,
    pub cell: f64,
    /// Plan diagonals allowed (45°).
    pub diagonal: bool,
    /// The heights a route keeps to, at a cost outside them.
    pub band: Option<(f64, f64)>,
    /// Searched at one height, the start's (a drain is then given its fall).
    pub flat: bool,
    pub costs: Costs,
}

/// Where a search ends.
#[derive(Clone, Debug)]
pub enum Goal {
    Point(P3),
    /// The side of a run's axis, `a` to `b`, kept `margin` from its ends: reached across it, never along it.
    Side {
        a: P3,
        b: P3,
        margin: f64,
    },
    /// Any point of these polylines (a tree grown so far).
    Tree(Vec<Vec<P3>>),
}

/// What a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub points: Vec<P3>,
    pub bends: usize,
    pub walls: usize,
    pub cost: f64,
}

/// The ways a route moves from a cell: along the axes, and the plan diagonals where they are allowed.
fn moves(diagonal: bool) -> Vec<[i64; 3]> {
    let mut m = vec![[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
    if diagonal {
        m.extend([[1, 1, 0], [1, -1, 0], [-1, 1, 0], [-1, -1, 0]]);
    }
    m
}

/// The grid: its first cell's centre, its cell, its size in cells each way, and each cell's flags.
pub struct Grid {
    o: P3,
    c: f64,
    n: [usize; 3],
    flags: Vec<u8>,
}

impl Grid {
    fn idx(&self, i: [usize; 3]) -> usize {
        (i[2] * self.n[1] + i[1]) * self.n[0] + i[0]
    }

    fn centre(&self, i: [usize; 3]) -> P3 {
        std::array::from_fn(|k| self.o[k] + self.c * i[k] as f64)
    }

    /// The cell nearest `p`, if the grid holds it.
    fn cell_of(&self, p: P3) -> Option<[usize; 3]> {
        let mut out = [0usize; 3];
        for k in 0..3 {
            let f = ((p[k] - self.o[k]) / self.c).round();
            if !f.is_finite() || f < 0.0 || f >= self.n[k] as f64 {
                return None;
            }
            out[k] = f as usize;
        }
        Some(out)
    }

    fn step(&self, i: [usize; 3], d: [i64; 3]) -> Option<[usize; 3]> {
        let mut out = [0usize; 3];
        for k in 0..3 {
            let v = i[k] as i64 + d[k];
            if v < 0 || v >= self.n[k] as i64 {
                return None;
            }
            out[k] = v as usize;
        }
        Some(out)
    }

    /// Marks with `flag` every cell whose centre comes nearer than `grow` to `shape`.
    fn mark(&mut self, shape: &Shape, grow: f64, flag: u8) {
        if shape.ring.len() < 3 || !(shape.lo.is_finite() && shape.hi.is_finite()) {
            return;
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &shape.ring {
            lo = [lo[0].min(p.0), lo[1].min(p.1)];
            hi = [hi[0].max(p.0), hi[1].max(p.1)];
        }
        let range = |k: usize, a: f64, b: f64| -> Option<(usize, usize)> {
            let first = ((a - grow - self.o[k]) / self.c).ceil().max(0.0);
            let last = ((b + grow - self.o[k]) / self.c).floor().min(self.n[k] as f64 - 1.0);
            (first.is_finite() && last.is_finite() && first <= last).then_some((first as usize, last as usize))
        };
        let (Some((i0, i1)), Some((j0, j1)), Some((k0, k1))) =
            (range(0, lo[0], hi[0]), range(1, lo[1], hi[1]), range(2, shape.lo, shape.hi))
        else {
            return;
        };
        for j in j0..=j1 {
            for i in i0..=i1 {
                let c = self.centre([i, j, 0]);
                if plan_distance(&shape.ring, P2(c[0], c[1])) >= grow {
                    continue;
                }
                for k in k0..=k1 {
                    let at = self.idx([i, j, k]);
                    if let Some(f) = self.flags.get_mut(at) {
                        *f |= flag;
                    }
                }
            }
        }
    }
}

/// How far `p` is from ring `ring` in plan: 0 inside it.
pub fn plan_distance(ring: &[P2], p: P2) -> f64 {
    if crate::geom::contains(ring, p) {
        return 0.0;
    }
    let n = ring.len();
    (0..n)
        .map(|k| {
            let (a, b) = (ring[k], ring[(k + 1) % n]);
            let ab = b - a;
            let l2 = ab.dot(ab);
            let t = if l2 > 0.0 { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            (p - (a + ab * t)).length()
        })
        .fold(f64::INFINITY, f64::min)
}

/// A state on the queue: its cost so far and its estimate, its cell, and the way it was entered.
#[derive(Clone, Copy, PartialEq)]
struct Open {
    f: f64,
    g: f64,
    at: usize,
    dir: u8,
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        // The least estimate first; of equal ones the farthest along, then the lowest cell, so the result is the same each run.
        o.f.total_cmp(&self.f).then(self.g.total_cmp(&o.g)).then(o.at.cmp(&self.at)).then(o.dir.cmp(&self.dir))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// The space a search covers: a box round `points`, grown by [`GROW`] (in height only to the band, where there is one).
fn space(ask: &Ask, points: &[P3]) -> Result<(P3, [usize; 3]), String> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    for k in 0..2 {
        lo[k] -= GROW;
        hi[k] += GROW;
    }
    match (ask.flat, ask.band) {
        (true, _) => (lo[2], hi[2]) = (ask.from[2], ask.from[2]),
        (false, Some((a, b))) => (lo[2], hi[2]) = (lo[2].min(a), hi[2].max(b)),
        (false, None) => (lo[2], hi[2]) = (lo[2] - GROW, hi[2] + GROW),
    }
    // The start on a cell's centre, so a route leaves it straight.
    let c = ask.cell;
    let mut o = [0.0; 3];
    let mut n = [0usize; 3];
    for k in 0..3 {
        let below = ((ask.from[k] - lo[k]) / c).ceil();
        let above = ((hi[k] - ask.from[k]) / c).ceil();
        let count = below + above + 1.0;
        if !(below.is_finite() && above.is_finite()) || count > MAX_ROUTE_CELLS as f64 {
            return Err(too_many(f64::INFINITY));
        }
        o[k] = ask.from[k] - below * c;
        n[k] = count as usize;
    }
    let cells = n[0] as f64 * n[1] as f64 * n[2] as f64;
    if cells > MAX_ROUTE_CELLS as f64 {
        return Err(too_many(cells));
    }
    Ok((o, n))
}

fn too_many(cells: f64) -> String {
    let said = if cells.is_finite() { format!("{cells:.0}") } else { "more".into() };
    format!(
        "the search would cover {said} cells, past the {MAX_ROUTE_CELLS} it may: give an `elevation` band ({{min, max}} or \
         ceiling_void), a larger `clearance_mm`, or route to a nearer target"
    )
}

/// The obstacles of `m` that may matter inside `lo`–`hi`, each with what it does: never `skip`. Walls cross at a cost when
/// `walls`, floors and roofs when `floors`; columns, beams, other runs, fittings and components never.
pub fn obstacles(m: &Model, skip: &[Id], lo: P3, hi: P3, walls: bool, floors: bool) -> Result<Vec<(Kind, Shape)>, String> {
    let inside = |b: &[P3; 2]| (0..3).all(|k| b[0][k] <= hi[k] && b[1][k] >= lo[k]);
    let mut chosen: Vec<(Id, &Element, Kind)> = Vec::new();
    for (&id, e) in m.elements.iter() {
        if skip.contains(&id) {
            continue;
        }
        let kind = match e {
            Element::Wall(_) => Some(if walls { Kind::Cross } else { Kind::Block }),
            Element::Floor(_) | Element::Roof(_) => Some(if floors { Kind::Cross } else { Kind::Block }),
            Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) | Element::Stair(_) | Element::Ramp(_) => {
                Some(Kind::Block)
            }
            Element::Component(_) => Some(Kind::Block),
            e if e.run().is_some() && !matches!(e.category(), "wire" | "cable" | "downconductor" | "groundconductor") => Some(Kind::Block),
            _ => None,
        };
        let Some(kind) = kind else { continue };
        // Where its box is known and lies outside, it is left out before its solids are made.
        if let crate::bounds::Bounds::Box(b) = crate::bounds::primitive(m, id)
            && !inside(&b)
        {
            continue;
        }
        if chosen.len() >= MAX_OBSTACLES {
            return Err(format!("more than {MAX_OBSTACLES} obstacles lie round the route: route a shorter way"));
        }
        chosen.push((id, e, kind));
    }
    let mut out = Vec::new();
    for (id, e, kind) in chosen {
        for (ring, a, b) in crate::view3d::plan_shapes(m, id, e) {
            let box_ = [[f64::INFINITY, f64::INFINITY, a], [f64::NEG_INFINITY, f64::NEG_INFINITY, b]];
            let mut bb = box_;
            for p in &ring {
                bb[0][0] = bb[0][0].min(p.0);
                bb[0][1] = bb[0][1].min(p.1);
                bb[1][0] = bb[1][0].max(p.0);
                bb[1][1] = bb[1][1].max(p.1);
            }
            if inside(&bb) {
                out.push((kind, Shape { ring, lo: a, hi: b }));
            }
        }
    }
    Ok(out)
}

/// The search: a route from `ask.from` to its goal round `obstacles`, or why there is none. `check` is called now and then,
/// and stops it with its error (Cancel, memory).
pub fn search(ask: &Ask, obstacles: &[(Kind, Shape)], check: &dyn Fn() -> Result<(), String>) -> Result<Found, String> {
    for v in [ask.reach, ask.cell] {
        if !v.is_finite() || v < 0.0 {
            return Err("the run's size and clearance must be finite and not negative".into());
        }
    }
    if ask.cell < MIN_CELL {
        return Err(format!("a cell is at least {MIN_CELL} mm"));
    }
    let mut ends = vec![ask.from];
    match &ask.goal {
        Goal::Point(p) => ends.push(*p),
        Goal::Side { a, b, .. } => {
            // Its point nearest the start: the space need not cover a long main end to end.
            ends.push(nearest_on(*a, *b, ask.from));
        }
        Goal::Tree(lines) => {
            let n: usize = lines.iter().map(Vec::len).sum();
            if n > MAX_GOAL_POINTS {
                return Err(format!("the tree to join has more than {MAX_GOAL_POINTS} points"));
            }
            ends.extend(lines.iter().flatten().copied());
        }
    }
    if ends.iter().flatten().any(|v| !v.is_finite()) {
        return Err("every point must be finite".into());
    }
    let (o, n) = space(ask, &ends)?;
    let cells = n[0] * n[1] * n[2];
    if let Some(budget) = crate::memory::Budget::start(cells as u64, 24)? {
        budget.check()?;
    }
    let mut grid = Grid { o, c: ask.cell, n, flags: vec![0u8; cells] };
    check()?;
    for (kind, shape) in obstacles {
        match kind {
            Kind::Block => grid.mark(shape, ask.reach + ask.cell / 2.0, BLOCK),
            // A wall is crossed where a cell's centre comes within half a cell of it, so no route slips through between
            // centres uncounted.
            Kind::Cross => grid.mark(shape, ask.cell / 2.0, WALL),
        }
    }
    check()?;
    let start = grid.cell_of(ask.from).ok_or("the start lies outside the space searched")?;
    // The start's own cell and the way out of it are free: a connector stands against what it is of.
    let out_dir = ask.out.and_then(|d| axis_of(d, ask.diagonal));
    let dirs = moves(ask.diagonal);
    let mut clear = vec![start];
    if let Some(k) = out_dir {
        let mut at = start;
        for _ in 0..((ask.reach / ask.cell).ceil() as usize + 1) {
            match grid.step(at, dirs[k]) {
                Some(q) => {
                    clear.push(q);
                    at = q;
                }
                None => break,
            }
        }
    }
    for c in clear {
        let at = grid.idx(c);
        if let Some(f) = grid.flags.get_mut(at) {
            *f &= !BLOCK;
        }
    }
    // The goal's cells, each with the exact point it reaches there.
    let goal = goal_cells(&mut grid, &ask.goal);
    if goal.is_empty() {
        return Err("the target lies outside the space searched".into());
    }
    let side_axis = match &ask.goal {
        Goal::Side { a, b, .. } => Some(crate::view3d::unit(crate::view3d::sub(*b, *a))),
        _ => None,
    };
    let target = ends[1..].to_vec();
    let h = |c: P3| -> f64 {
        target
            .iter()
            .map(|t| {
                let d: [f64; 3] = std::array::from_fn(|k| (c[k] - t[k]).abs());
                let plan = if ask.diagonal { d[0].max(d[1]) + (2f64.sqrt() - 1.0) * d[0].min(d[1]) } else { d[0] + d[1] };
                if ask.flat { plan } else { plan + d[2] }
            })
            .fold(f64::INFINITY, f64::min)
    };
    let none = dirs.len() as u8;
    let state = |at: usize, dir: u8| at * (dirs.len() + 1) + dir as usize;
    let mut best: HashMap<usize, (f64, usize)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    let s0 = grid.idx(start);
    let d0 = out_dir.map_or(none, |k| k as u8);
    best.insert(state(s0, d0), (0.0, usize::MAX));
    heap.push(Open { f: h(grid.centre(start)), g: 0.0, at: s0, dir: d0 });
    let unflat = |i: usize| -> [usize; 3] {
        let x = i % grid.n[0];
        let y = (i / grid.n[0]) % grid.n[1];
        [x, y, i / (grid.n[0] * grid.n[1])]
    };
    let mut pops = 0usize;
    let mut reached: Option<(usize, u8)> = None;
    while let Some(Open { g, at, dir, .. }) = heap.pop() {
        if best.get(&state(at, dir)).is_some_and(|(b, _)| g > *b + 1e-9) {
            continue;
        }
        pops += 1;
        if pops > MAX_EXPANSIONS {
            return Err(format!(
                "the search took more than {MAX_EXPANSIONS} steps without reaching the target: give an `elevation` band or route a shorter way"
            ));
        }
        if pops.is_multiple_of(4096) {
            check()?;
        }
        if goal.contains_key(&at) && arrives(side_axis, dir, &dirs) && (at != s0 || matches!(ask.goal, Goal::Point(_))) {
            reached = Some((at, dir));
            break;
        }
        let here = unflat(at);
        let in_wall = grid.flags.get(at).is_some_and(|f| f & WALL != 0);
        for (k, d) in dirs.iter().enumerate() {
            if ask.flat && d[2] != 0 {
                continue;
            }
            // Never straight back into where it starts.
            if at == s0 && out_dir.is_some_and(|o| opposite(dirs[o], *d)) {
                continue;
            }
            if dir != none && opposite(dirs[dir as usize], *d) {
                continue;
            }
            let Some(q) = grid.step(here, *d) else { continue };
            let qi = grid.idx(q);
            let flags = grid.flags.get(qi).copied().unwrap_or(BLOCK);
            if flags & BLOCK != 0 && !goal.contains_key(&qi) {
                continue;
            }
            let len = ask.cell * if d[0] != 0 && d[1] != 0 { 2f64.sqrt() } else { 1.0 };
            let mut cost = len;
            if d[2] != 0 {
                cost += ask.costs.rise * len;
            }
            if dir != none && dir as usize != k {
                cost += ask.costs.bend;
            }
            if flags & WALL != 0 {
                cost += if in_wall { 4.0 * len } else { ask.costs.wall };
            }
            if let Some((a, b)) = ask.band {
                let z = grid.centre(q)[2];
                if z < a - 1e-6 || z > b + 1e-6 {
                    cost += ask.costs.band * len;
                }
            }
            let ng = g + cost;
            let key = state(qi, k as u8);
            if best.get(&key).is_some_and(|(b, _)| *b <= ng + 1e-9) {
                continue;
            }
            best.insert(key, (ng, state(at, dir)));
            heap.push(Open { f: ng + h(grid.centre(q)), g: ng, at: qi, dir: k as u8 });
        }
    }
    let Some((end, end_dir)) = reached else {
        return Err("no way round the obstacles reaches the target: allow crossing walls (`penetrate`), widen the `elevation` band or lessen the `clearance_mm`".into());
    };
    // Back along the states, from the goal.
    let mut cells_back = vec![end];
    let mut key = state(end, end_dir);
    let cost = best.get(&key).map_or(0.0, |(g, _)| *g);
    let mut guard = 0usize;
    while let Some(&(_, prev)) = best.get(&key) {
        if prev == usize::MAX || guard > MAX_EXPANSIONS {
            break;
        }
        guard += 1;
        key = prev;
        cells_back.push(prev / (dirs.len() + 1));
    }
    cells_back.reverse();
    let centres: Vec<P3> = cells_back.iter().map(|&i| grid.centre(unflat(i))).collect();
    let exact_end = goal.get(&end).copied().unwrap_or(centres[centres.len() - 1]);
    let mut points = corners(&centres);
    snap_ends(&mut points, ask.from, exact_end);
    let walls = crossings(&grid, &cells_back);
    let bends = points.len().saturating_sub(2);
    Ok(Found { points, bends, walls, cost })
}

/// Whether arriving the way `dir` reaches a goal: across a run's side (never along it), or anyhow elsewhere.
fn arrives(side: Option<P3>, dir: u8, dirs: &[[i64; 3]]) -> bool {
    let Some(axis) = side else { return true };
    let Some(d) = dirs.get(dir as usize) else { return false };
    let dv = crate::view3d::unit([d[0] as f64, d[1] as f64, d[2] as f64]);
    crate::view3d::dot(dv, axis).abs() < 0.5
}

fn opposite(a: [i64; 3], b: [i64; 3]) -> bool {
    (0..3).all(|k| a[k] == -b[k])
}

/// The move nearest direction `d`, where one is within about 10° of it.
fn axis_of(d: P3, diagonal: bool) -> Option<usize> {
    let u = crate::view3d::unit(d);
    if !u.iter().all(|v| v.is_finite()) {
        return None;
    }
    moves(diagonal)
        .iter()
        .enumerate()
        .map(|(k, m)| (k, crate::view3d::dot(u, crate::view3d::unit([m[0] as f64, m[1] as f64, m[2] as f64]))))
        .filter(|(_, c)| *c > 0.985)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// The point of segment `a`–`b` nearest `p`.
pub fn nearest_on(a: P3, b: P3, p: P3) -> P3 {
    let ab = crate::view3d::sub(b, a);
    let l2 = crate::view3d::dot(ab, ab);
    let t = if l2 > 0.0 { (crate::view3d::dot(crate::view3d::sub(p, a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
    std::array::from_fn(|k| a[k] + ab[k] * t)
}

/// The goal's cells, each with the exact point a route reaching it ends at; they are taken out of every obstacle.
fn goal_cells(grid: &mut Grid, goal: &Goal) -> HashMap<usize, P3> {
    let mut out = HashMap::new();
    let mut put = |grid: &mut Grid, p: P3, exact: P3| {
        if let Some(c) = grid.cell_of(p) {
            let i = grid.idx(c);
            out.entry(i).or_insert(exact);
        }
    };
    let along = |grid: &mut Grid, a: P3, b: P3, t0: f64, t1: f64, put: &mut dyn FnMut(&mut Grid, P3, P3)| {
        let len = crate::routing::fitting::dist(a, b);
        let steps = ((len / (grid.c / 4.0)).ceil() as usize).min(MAX_GOAL_POINTS * 4);
        for s in 0..=steps {
            let t = if steps == 0 { 0.0 } else { s as f64 / steps as f64 };
            if t + 1e-12 < t0 || t > t1 + 1e-12 {
                continue;
            }
            let p: P3 = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
            if let Some(c) = grid.cell_of(p) {
                let centre = grid.centre(c);
                put(grid, p, nearest_on(a, b, centre));
            }
        }
    };
    match goal {
        Goal::Point(p) => put(grid, *p, *p),
        Goal::Side { a, b, margin } => {
            let len = crate::routing::fitting::dist(*a, *b);
            if len > 2.0 * margin {
                along(grid, *a, *b, margin / len, 1.0 - margin / len, &mut put);
            }
        }
        Goal::Tree(lines) => {
            for line in lines {
                if line.len() == 1 {
                    put(grid, line[0], line[0]);
                }
                for w in line.windows(2) {
                    along(grid, w[0], w[1], 0.0, 1.0, &mut put);
                }
            }
        }
    }
    for i in out.keys() {
        if let Some(f) = grid.flags.get_mut(*i) {
            *f &= !BLOCK;
        }
    }
    out
}

/// The corners of a path of cell centres: where its way changes.
fn corners(c: &[P3]) -> Vec<P3> {
    let mut out: Vec<P3> = Vec::new();
    for (k, p) in c.iter().enumerate() {
        if k == 0 || k == c.len() - 1 {
            out.push(*p);
            continue;
        }
        let a = crate::view3d::unit(crate::view3d::sub(*p, c[k - 1]));
        let b = crate::view3d::unit(crate::view3d::sub(c[k + 1], *p));
        if crate::view3d::dot(a, b) < 1.0 - 1e-9 {
            out.push(*p);
        }
    }
    if out.len() == 1 {
        out.push(out[0]);
    }
    out
}

/// The path's first leg moved onto where it really starts and its last onto where it really ends, keeping each leg's way:
/// the leg's other coordinates take the end's. Where one leg would have to go both, a jog is put in at the start.
fn snap_ends(p: &mut Vec<P3>, from: P3, to: P3) {
    let n = p.len();
    if n < 2 {
        *p = vec![from, to];
        return;
    }
    let axis_of_leg = |a: P3, b: P3| -> Option<usize> {
        let moved: Vec<usize> = (0..3).filter(|&k| (a[k] - b[k]).abs() > 1e-9).collect();
        (moved.len() == 1).then(|| moved[0])
    };
    // The first leg's constant coordinates are the start's.
    if let Some(k) = axis_of_leg(p[0], p[1]) {
        for j in 0..3 {
            if j != k {
                p[1][j] = from[j];
            }
        }
    }
    p[0] = from;
    let n = p.len();
    if let Some(k) = axis_of_leg(p[n - 2], p[n - 1]).or_else(|| axis_of_leg(p[n - 2], to)) {
        let shared = n == 2;
        for j in 0..3 {
            if j != k {
                p[n - 2][j] = to[j];
            }
        }
        if shared {
            // One leg both ways: start it where it starts, jog to the end's line.
            let first = p[0];
            if (0..3).any(|j| j != k && (first[j] - to[j]).abs() > 1e-9) {
                p.insert(1, first);
                let mut jog = first;
                for j in 0..3 {
                    if j != k {
                        jog[j] = to[j];
                    }
                }
                p[1] = jog;
            }
        }
    }
    let n = p.len();
    p[n - 1] = to;
    // Legs of no length, and corners that no longer turn, go.
    let mut out: Vec<P3> = Vec::new();
    for q in p.iter() {
        if out.last().is_some_and(|l| crate::routing::fitting::dist(*l, *q) < 1e-9) {
            continue;
        }
        out.push(*q);
    }
    let mut k = 1;
    while k + 1 < out.len() {
        let a = crate::view3d::unit(crate::view3d::sub(out[k], out[k - 1]));
        let b = crate::view3d::unit(crate::view3d::sub(out[k + 1], out[k]));
        if crate::view3d::dot(a, b) > 1.0 - 1e-9 {
            out.remove(k);
        } else {
            k += 1;
        }
    }
    if out.len() == 1 {
        out.push(out[0]);
    }
    *p = out;
}

/// How many times a path of cells goes into a wall.
fn crossings(grid: &Grid, cells: &[usize]) -> usize {
    let mut n = 0;
    let mut inside = false;
    for &i in cells {
        let w = grid.flags.get(i).is_some_and(|f| f & WALL != 0);
        if w && !inside {
            n += 1;
        }
        inside = w;
    }
    n
}
