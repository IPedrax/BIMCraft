//! What a dimension measures of a stair by name ([`StairLine`]): a flight's foot, head and faces, and where its headroom is
//! least; how many risers or treads lie between two of them; and the dimensions the `stair_dimensions` command places.

use serde::{Deserialize, Serialize};

use super::{Run, stair, treads};
use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{DimKind, Dimension, Element, Face, Line, Model, Orient, Reference, Section, Stair};

/// One of a stair's lines, kept by the flight it is of (0 the lowest, a stair of several storeys' counted on up it) and
/// never by its place among the stair's edges, so that it stays on it as risers come and go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StairLine {
    /// The height a flight starts from, in a section or an elevation; in plan, its first riser.
    Foot(u32),
    /// The height it climbs to; in plan, its last riser.
    Head(u32),
    /// Its first and its last riser, upright where a view sees them edge on.
    FirstRiser(u32),
    LastRiser(u32),
    /// The sides of what is walked on, looking up it: between its closed stringers, or its edges where it has none.
    ClearLeft(u32),
    ClearRight(u32),
    /// Where its headroom is least: the step there, and the underside over it. Only in a section or an elevation.
    HeadroomStep,
    HeadroomOver,
}

impl StairLine {
    fn flight(self) -> Option<u32> {
        match self {
            Self::Foot(i) | Self::Head(i) | Self::FirstRiser(i) | Self::LastRiser(i) | Self::ClearLeft(i) | Self::ClearRight(i) => Some(i),
            Self::HeadroomStep | Self::HeadroomOver => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Foot(_) => "flight's foot",
            Self::Head(_) => "flight's head",
            Self::FirstRiser(_) => "flight's first riser",
            Self::LastRiser(_) => "flight's last riser",
            Self::ClearLeft(_) => "flight's clear left side",
            Self::ClearRight(_) => "flight's clear right side",
            Self::HeadroomStep => "step of least headroom",
            Self::HeadroomOver => "underside of least headroom",
        }
    }
}

/// How far up a step is looked for something over it, mm: past that, nobody calls it headroom.
const LOOK_UP: f64 = 10_000.0;

/// Where stair `st`'s headroom is least: the place in plan, the step's height, and the height of what is over it. A floor, a
/// ceiling, a roof or a beam ([`super::headroom`]), or the stair's own flight or landing above. None under the open sky.
pub fn least_headroom(m: &Model, st: &Stair) -> Option<(P2, f64, f64)> {
    let over = super::over_steps(m, st, LOOK_UP).into_iter().flat_map(|(_, steps)| steps);
    let mut found: Vec<(P2, f64, f64)> = over.map(|(ring, z, clear)| (geom::centroid(&ring), z, z + clear)).collect();
    // The stair's own flights: what is over a step by more than the steps next to it reach.
    let each = m.flight(st).1;
    let parts: Vec<(Vec<P2>, crate::walls::Plane, [P2; 2])> = super::parts(m, st)
        .unwrap_or_default()
        .into_iter()
        .map(|(ring, low, _)| {
            let bounds = bounds(&ring);
            (ring, low, bounds)
        })
        .collect();
    for (ring, z) in treads(m, st) {
        let c = geom::centroid(&ring);
        for q in std::iter::once(c).chain(ring.iter().map(|q| *q + (c - *q) * 0.05)) {
            let under = (parts.iter())
                .filter(|(_, _, [lo, hi])| q.0 >= lo.0 && q.0 <= hi.0 && q.1 >= lo.1 && q.1 <= hi.1)
                .filter(|(part, low, _)| low.at(q) > z + 3.0 * each && geom::contains(part, q))
                .map(|(_, low, _)| low.at(q))
                .reduce(f64::min);
            found.extend(under.filter(|u| u - z <= LOOK_UP).map(|u| (c, z, u)));
        }
    }
    found.into_iter().min_by(|a, b| (a.2 - a.1).total_cmp(&(b.2 - b.1)))
}

fn bounds(ring: &[P2]) -> [P2; 2] {
    ring.iter().fold([P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)], |[lo, hi], q| {
        [P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))]
    })
}

/// How far each side of `run` that is walked on stands from its middle: left looking up it, then right.
fn clear(m: &Model, st: &Stair, run: &Run) -> [f64; 2] {
    match m.types.stair.get(&st.type_name) {
        Some(t) => super::treads::edges(t, super::treads::sides(t, st), run.width).map(|e| e.to),
        None => [run.width / 2.0; 2],
    }
}

fn flight(runs: &[Run], line: StairLine) -> Result<&Run, String> {
    let i = line.flight().unwrap_or(0);
    (runs.get(i as usize))
        .filter(|r| r.risers > 0)
        .ok_or_else(|| format!("it has no flight {i}: its flights are counted from 0, and it has {}", runs.len()))
}

/// Line `line` of stair `st` in plan, or why there is none.
pub fn in_plan(m: &Model, st: &Stair, line: StairLine) -> Result<Line, String> {
    if line.flight().is_none() {
        return Err(format!("the {} is a height: measure it in a section or an elevation", line.name()));
    }
    let runs = stair(m, st).runs;
    let run = flight(&runs, line)?;
    Ok(plan_line(m, st, run, line))
}

fn plan_line(m: &Model, st: &Stair, run: &Run, line: StairLine) -> Line {
    let (n, half) = (run.u.perp(), run.width / 2.0);
    match line {
        StairLine::Head(_) | StairLine::LastRiser(_) => (run.end() - n * half, run.end() + n * half),
        StairLine::ClearLeft(_) => (run.start + n * clear(m, st, run)[0], run.end() + n * clear(m, st, run)[0]),
        StairLine::ClearRight(_) => (run.start - n * clear(m, st, run)[1], run.end() - n * clear(m, st, run)[1]),
        _ => (run.start - n * half, run.start + n * half),
    }
}

/// Line `line` of stair `st` as section line `s` sees it, in the view's terms (along the line, and up): a height, level across
/// the flight; or a riser or a side, upright, where it stands square to the view line.
pub(crate) fn in_section(m: &Model, st: &Stair, line: StairLine, s: &Section) -> Result<Line, String> {
    let u = (s.end - s.start).unit();
    let along = |q: P2| (q - s.start).dot(u);
    if line.flight().is_none() {
        let (at, step, over) = least_headroom(m, st).ok_or("nothing is over the stair: it has no headroom to measure")?;
        let (x, z) = (along(at), if line == StairLine::HeadroomStep { step } else { over });
        return Ok((P2(x - st.tread / 2.0, z), P2(x + st.tread / 2.0, z)));
    }
    let runs = stair(m, st).runs;
    let run = flight(&runs, line)?;
    if let StairLine::Foot(_) | StairLine::Head(_) = line {
        let z = if let StairLine::Foot(_) = line { run.z.0 } else { run.z.1 };
        let xs: Vec<f64> = run.ring().into_iter().map(along).collect();
        let (x0, x1) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        return Ok((P2(x0, z), P2(x1, z)));
    }
    let (a, b) = plan_line(m, st, run, line);
    // A flight of one riser is no longer than its line, and its sides have no way to run.
    let way = if a.dist(b) > 1e-6 { (b - a).unit() } else { run.u };
    if u.dot(way).abs() > 1e-6 {
        return Err(format!("the {} isn't square to the view line, so the view doesn't see it edge on", line.name()));
    }
    let rise = (run.z.1 - run.z.0) / f64::from(run.risers.max(1));
    let (low, high) = match line {
        StairLine::FirstRiser(_) => (run.z.0, run.z.0 + rise),
        StairLine::LastRiser(_) => (run.z.1 - rise, run.z.1),
        _ => run.z,
    };
    Ok((P2(along(a), low), P2(along(a), high)))
}

/// Stair `st`'s lines a dimension in a section or an elevation may take: of each flight, and where its headroom is least.
pub fn lines(m: &Model, st: &Stair) -> Vec<StairLine> {
    let flights = u32::try_from(stair(m, st).runs.len()).unwrap_or(0);
    let of = |i| {
        use StairLine::{ClearLeft, ClearRight, FirstRiser, Foot, Head, LastRiser};
        [Foot(i), Head(i), FirstRiser(i), LastRiser(i), ClearLeft(i), ClearRight(i)]
    };
    (0..flights).flat_map(of).chain([StairLine::HeadroomStep, StairLine::HeadroomOver]).collect()
}

/// What lies between two of a stair's lines, `length` apart: how many, of what, and how long each is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    pub count: u32,
    pub risers: bool,
    pub each: f64,
}

/// Where a reference to `st` stands on it, in plan: its flight, and how many treads up it.
fn tread_at(runs: &[Run], face: Face) -> Option<(u32, u32)> {
    match face {
        Face::Stair(StairLine::Foot(i) | StairLine::FirstRiser(i)) => Some((i, 0)),
        Face::Stair(StairLine::Head(i) | StairLine::LastRiser(i)) => Some((i, runs.get(i as usize)?.risers.checked_sub(1)?)),
        // A picked edge, by its place in `reference_edges`: a flight's sides, its foot, its head, then its other risers.
        Face::Edge(k) => {
            let mut k = k;
            for (i, run) in runs.iter().enumerate() {
                // An edge of no length is left out of that list, so a flight of one riser has no sides there.
                let sides = if run.length > 1e-6 { 2 } else { 0 };
                let own = sides + 2 + run.risers.saturating_sub(1);
                if k < own {
                    let up = match k.checked_sub(sides)? {
                        0 => 0,
                        1 => run.risers.checked_sub(1)?,
                        r => r - 1,
                    };
                    return Some((u32::try_from(i).ok()?, up));
                }
                k -= own;
            }
            None
        }
        _ => None,
    }
}

/// The steps between each reference of dimension `d` and the next, by where they stand ([`Model::stations`]): risers between
/// two heights, treads between two risers. None where they aren't two such lines of one stair, or what is between them isn't
/// steps all of a size. A stair is laid out once for the parts that measure it one after another.
pub fn between(m: &Model, d: &Dimension) -> Vec<Option<Steps>> {
    let heights = d.view.is_some_and(|v| m.section_geometry(v).is_some());
    let mut last: Option<(&Reference, Vec<Run>)> = None;
    let stations = m.stations(d).1;
    (stations.windows(2))
        .map(|w| {
            let [(x, _, a), (y, _, b)] = w else { return None };
            if a.id != b.id || a.link != b.link || a.point.is_some() || b.point.is_some() {
                return None;
            }
            if last.as_ref().is_none_or(|(r, _)| (r.id, r.link) != (a.id, a.link)) {
                last = Some((a, runs_of(m, a)?));
            }
            steps(&last.as_ref()?.1, heights, a, b, y - x)
        })
        .collect()
}

/// The runs of the stair `r` is on, in the model or a linked one.
fn runs_of(m: &Model, r: &Reference) -> Option<Vec<Run>> {
    let m = match r.link {
        Some(link) => m.link_map(link).ok()?.0,
        None => m,
    };
    let Some(Element::Stair(st)) = m.elements.get(r.id) else { return None };
    Some(stair(m, st).runs)
}

/// The steps between `a` and `b` of a stair of `runs`, `length` apart in a view that sees `heights` or a plan.
fn steps(runs: &[Run], heights: bool, a: &Reference, b: &Reference, length: f64) -> Option<Steps> {
    let length = length.abs();
    // A size is one where a millimetre in all doesn't tell them apart.
    let alike = |count: u32, each: f64| count > 1 && each > 1.0 && (f64::from(count) * each - length).abs() < 1.0;
    if heights
        && let (Face::Stair(p @ (StairLine::Foot(_) | StairLine::Head(_))), Face::Stair(q @ (StairLine::Foot(_) | StairLine::Head(_)))) =
            (a.face, b.face)
    {
        // Risers up to each: those of the flights under it, and its own at its head.
        let up = |l: StairLine| -> Option<(u32, f64)> {
            let i = l.flight()? as usize;
            let run = runs.get(i)?;
            let under: u32 = runs.iter().take(i).map(|r| r.risers).sum();
            Some(if let StairLine::Head(_) = l { (under + run.risers, run.z.1) } else { (under, run.z.0) })
        };
        let (x, y) = (up(p)?, up(q)?);
        let (low, high) = if x.0 <= y.0 { (x, y) } else { (y, x) };
        let count = high.0 - low.0;
        let each = (high.1 - low.1) / f64::from(count.max(1));
        let same = (runs.iter())
            .filter(|r| r.z.0 >= low.1 - 1e-6 && r.z.1 <= high.1 + 1e-6)
            .all(|r| ((r.z.1 - r.z.0) / f64::from(r.risers.max(1)) - each).abs() < 0.05);
        return (same && alike(count, each)).then_some(Steps { count, risers: true, each });
    }
    let ((i, x), (j, y)) = (tread_at(runs, a.face)?, tread_at(runs, b.face)?);
    let each = runs.get(i as usize)?.going();
    let count = x.abs_diff(y);
    (i == j && alike(count, each)).then_some(Steps { count, risers: false, each })
}

/// Whether dimension `d` has steps to count, so that its `steps` changes what it reads: what the window offers it by.
pub fn countable(m: &Model, d: &Dimension) -> bool {
    matches!(d.kind, DimKind::Aligned | DimKind::Linear) && between(m, d).iter().any(Option::is_some)
}

/// Whether section `s` shows any of what stands on `ring` between two heights: past its near clip, before its far one, and
/// within its crop.
fn sees(s: &Section, ring: &[P2], z: (f64, f64)) -> bool {
    let past = ring.iter().map(|q| (*q - s.start).dot(s.looking()));
    let (first, last) = past.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let near = s.near.unwrap_or(0.0);
    // What only touches a clip with its edge isn't seen.
    let touch = if ring.len() > 1 { 1.0 } else { 0.0 };
    last >= near + touch && s.depth.is_none_or(|d| first <= d - touch) && s.crop.is_none_or(|[low, high]| z.1 > low && z.0 < high)
}

/// How short on the paper, mm, a flight is whose numbers may take three lines.
const SHORT: f64 = 40.0;

/// The dimensions of stair `id` in `view`: a plan of the storey its flights climb from, or a section or an elevation. In plan,
/// the treads along each flight, on the side away from the stair's middle, and the width between its stringers, a width for
/// each that differs; in a section, the risers up its flights, its whole rise, the treads of the flights that run along the
/// view, and the headroom where it is least. `scale` is the view's, 1 : n; what goes wrong is said, not left out.
pub fn placed(m: &Model, id: Id, st: &Stair, view: Placing, scale: f64) -> Result<Vec<Dimension>, String> {
    let runs = stair(m, st).runs;
    let mut flights: Vec<(u32, Run)> = (0u32..).zip(runs.iter().copied()).filter(|(_, r)| r.risers > 1).collect();
    if flights.is_empty() {
        return Err("it has no straight flight to dimension".into());
    }
    if let Placing::Section(guid) = view {
        let s = m.section_geometry(guid).ok_or("the view is no section or elevation")?;
        flights.retain(|(_, r)| sees(&s, &r.ring(), r.z));
        if flights.is_empty() {
            return Err("the view shows none of its flights: they are behind it, past its far clip or outside its crop".into());
        }
    }
    let guid = m.guid(id);
    let refs = |lines: &[StairLine]| lines.iter().map(|l| Reference::line(guid, Face::Stair(*l))).collect::<Vec<_>>();
    // Off what it measures, and the next line past that, on the paper.
    // Room for one or two lines of numbers; by a flight short on the paper, for three, level beside its height.
    let short = flights.iter().map(|(_, r)| r.length.min(r.z.1 - r.z.0)).fold(f64::INFINITY, f64::min) < SHORT * scale;
    let (near, beside) = if short { (14.0 * scale, 24.0 * scale) } else { (9.0 * scale, 9.0 * scale) };
    let step = near;
    let mut out = Vec::new();
    match view {
        Placing::Plan { level, view, ceiling } => {
            let make = |lines: &[StairLine], at: P2, steps: bool| Dimension {
                level,
                view,
                ceiling,
                refs: refs(lines),
                at,
                steps,
                type_name: m.dimension_type_for_new(DimKind::Aligned),
                ..Dimension::default()
            };
            // The flights of the stair's own storey that leaves this level: a level at a landing is no storey of it, and its
            // foot may stand off its level. Another level at the same height shows the same floor.
            let floor = m.elevation(level);
            let storeys = m.storeys(st);
            let storey = (storeys.iter().find(|(g, ..)| *g == level))
                .or_else(|| storeys.iter().find(|(g, ..)| (m.elevation(*g) - floor).abs() < 1.0));
            let (foot, head) = storey.map_or((f64::INFINITY, f64::INFINITY), |(_, z, rise)| (*z, z + rise));
            let here: Vec<&(u32, Run)> = flights.iter().filter(|(_, r)| r.z.0 > foot - 1.0 && r.z.0 < head - 1.0).collect();
            if here.is_empty() {
                return Err("no flight of it climbs from this plan's storey".into());
            }
            let corners: Vec<P2> = here.iter().flat_map(|(_, r)| r.ring()).collect();
            let [lo, hi] = bounds(&corners);
            let middle = (lo + hi) * 0.5;
            let mut widths: Vec<f64> = Vec::new();
            for (i, r) in here {
                let centre = (r.start + r.end()) * 0.5;
                let n = r.u.perp();
                // Away from the stair's middle; of a stair of one flight, on its right.
                let side = if (centre - middle).dot(n) > 1.0 { 1.0 } else { -1.0 };
                out.push(make(&[StairLine::Foot(*i), StairLine::Head(*i)], centre + n * (side * (r.width / 2.0 + near)), true));
                let [left, right] = clear(m, st, r);
                if left + right > 1.0 && !widths.iter().any(|w| (w - left - right).abs() < 1.0) {
                    widths.push(left + right);
                    out.push(make(&[StairLine::ClearLeft(*i), StairLine::ClearRight(*i)], r.start - r.u * near, false));
                }
            }
        }
        Placing::Section(guid) => {
            let s = m.section_geometry(guid).ok_or("the view is no section or elevation")?;
            let make = |lines: &[StairLine], at: P2, orient: Orient, steps: bool| Dimension {
                level: guid,
                view: Some(guid),
                kind: DimKind::Linear,
                orient: Some(orient),
                refs: refs(lines),
                at,
                steps,
                type_name: m.dimension_type_for_new(DimKind::Linear),
                ..Dimension::default()
            };
            let u = (s.end - s.start).unit();
            let xs: Vec<f64> = flights.iter().flat_map(|(_, r)| r.ring()).map(|q| (q - s.start).dot(u)).collect();
            let left = xs.iter().copied().fold(f64::INFINITY, f64::min);
            let (Some((first, low)), Some((last, high))) = (flights.first(), flights.last()) else { return Ok(out) };
            // A landing's height once: the head of one flight is the foot of the next. A flight the view doesn't show parts them.
            for part in flights.chunk_by(|(_, a), (_, b)| (a.z.1 - b.z.0).abs() < 1.0) {
                let mut heights: Vec<StairLine> = part.first().map(|(i, _)| StairLine::Foot(*i)).into_iter().collect();
                heights.extend(part.iter().map(|(i, _)| StairLine::Head(*i)));
                let mid = part.first().zip(part.last()).map_or(0.0, |((_, a), (_, b))| (a.z.0 + b.z.1) / 2.0);
                out.push(make(&heights, P2(left - near, mid), Orient::Vertical, true));
            }
            let mid = (low.z.0 + high.z.1) / 2.0;
            if flights.len() > 1 {
                out.push(make(&[StairLine::Foot(*first), StairLine::Head(*last)], P2(left - near - beside, mid), Orient::Vertical, false));
            }
            // Flights one over another alike are dimensioned once: the lowest's under the stair, the others' over all of it, each
            // from the highest like it, so that no line crosses a flight.
            let along = |r: &Run| {
                let (a, b) = ((r.start - s.start).dot(u), (r.end() - s.start).dot(u));
                (a.min(b).round() as i64, a.max(b).round() as i64, r.risers)
            };
            let level: Vec<&(u32, Run)> = flights.iter().filter(|(_, r)| r.u.dot(u).abs() > 1.0 - 1e-6).collect();
            let top = flights.iter().map(|(_, r)| r.z.1).fold(f64::NEG_INFINITY, f64::max);
            let mut done = Vec::new();
            for (i, r) in &level {
                let like = along(r);
                if done.contains(&like) {
                    continue;
                }
                let over = done.len();
                done.push(like);
                let (i, y) = if i == first {
                    (*i, r.z.0 - near)
                } else {
                    let row = if done.contains(&along(low)) { over.saturating_sub(1) } else { over };
                    let highest = level.iter().rev().find(|(_, x)| along(x) == like).map_or(*i, |(k, _)| *k);
                    (highest, top + near + step * row as f64)
                };
                let x = ((r.start + r.end()) * 0.5 - s.start).dot(u);
                out.push(make(&[StairLine::FirstRiser(i), StairLine::LastRiser(i)], P2(x, y), Orient::Horizontal, true));
            }
            // A floor not yet cut open over the stair leaves none: that is `stair_check`'s to say, not a dimension of nothing.
            if let Some((at, step, over)) =
                least_headroom(m, st).filter(|(at, step, over)| over - step > 1.0 && sees(&s, &[*at], (*step, *over)))
            {
                let at = P2((at - s.start).dot(u), (step + over) / 2.0);
                out.push(make(&[StairLine::HeadroomStep, StairLine::HeadroomOver], at, Orient::Vertical, false));
            }
        }
    }
    Ok(out)
}

/// The view [`placed`] places dimensions in.
#[derive(Clone, Copy, Debug)]
pub enum Placing {
    Plan { level: Guid, view: Option<Guid>, ceiling: bool },
    Section(Guid),
}
