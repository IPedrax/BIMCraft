//! F6: Revit's Blend, Sweep and Swept Blend, and their voids. A form's `sketch` is always drawn in its host plane's axes: an
//! extrusion's or a revolve's profile, a Blend's base, a Sweep's or a Swept Blend's path. A Blend adds its `top` (the same
//! plane's axes, at `to` along its normal, the base at `from`); a Sweep adds its `sweep.profile` and a Swept Blend its
//! `sweep.profile` and `sweep.end`, drawn in the profile plane's axes: x to the right of someone looking along the path, y
//! along the host's normal, origin on the path. A Sweep's profile plane is shown at the middle of the path's first line
//! (Revit's default profile plane location); a Swept Blend's two at the path's start and end.
//!
//! Built here into triangles, every one turned out (by the solid's signed volume, whatever way it was drawn), as closed
//! solids: a Blend's sides join its base's and top's vertices as [`mapped`] pairs them (Revit's default vertex connection,
//! turned by `twist`, Edit Vertices' Twist); a Sweep's profile is carried along the path, mitred at each bend, capped at
//! an open path's ends; a Swept Blend's profile turns from the first into the second evenly along its whole path, mitred the same. A path that
//! needn't lie on the host is `sweep.path`, in place of the sketch ([`super::route`]).

use serde::{Deserialize, Serialize};

use super::faces::{FormFace, Table, Traced, line_key};
use super::kernel::Mesh;
use super::route::{PathLeg, Route};
use super::sketch::{FormLine, MAX_SKETCH};
use super::{Expr, Form, Frame};
use crate::geom::{P2, Region};
use crate::model::TOL;
use crate::sketch::SketchLine;
use crate::view3d::{P3, add, cross, dot, mul, sub};

/// Points a built ring or path may have: past it, a form is refused rather than built.
pub const MAX_RING: usize = 4096;

/// What a form is, by what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormKind {
    Extrusion,
    Revolve,
    Blend,
    Sweep,
    SweptBlend,
    /// Model by Code: a script makes it ([`super::code`]).
    Code,
}

impl FormKind {
    /// Revit's name for it.
    pub fn name(self) -> &'static str {
        match self {
            FormKind::Extrusion => "Extrusion",
            FormKind::Revolve => "Revolve",
            FormKind::Blend => "Blend",
            FormKind::Sweep => "Sweep",
            FormKind::SweptBlend => "Swept Blend",
            FormKind::Code => "Model by Code",
        }
    }

    /// Whether its `sketch` is a path a profile is swept along.
    pub fn swept(self) -> bool {
        matches!(self, FormKind::Sweep | FormKind::SweptBlend)
    }
}

/// A Sweep's profile, or a Swept Blend's two: drawn in the profile plane's axes (x to the right looking along the path, y
/// along the host's normal), square to the path.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Swept {
    /// The profile; a Swept Blend's first, at its path's start.
    #[serde(default)]
    pub profile: Vec<FormLine>,
    /// A Swept Blend's second profile, at its path's end; none, a Sweep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub end: Vec<FormLine>,
    /// A Sweep's profile, or a Swept Blend's first, taken from a profile family it nests, in place of `profile` lines of its
    /// own ([`super::profile::ProfileUse`]): Revit's Select Profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<super::profile::ProfileUse>,
    /// A Swept Blend's second profile taken from a profile family, in place of `end` lines of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_family: Option<super::profile::ProfileUse>,
    /// Its path, where it isn't the form's sketch: a chain of other forms' edges, reference lines and lines drawn on planes of
    /// their own ([`super::route`]). The sketch is then empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<PathLeg>,
    /// Which face of the edge its path's first leg follows the profile stands on, its +y pointing out of it: the first the leg
    /// names without it. The later legs' faces have no say, since the profile is carried on from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_face: Option<FormFace>,
}

impl Swept {
    /// The forms, their faces and the reference lines its path follows given to `to` ([`PathLeg::rename`]), as a copy names
    /// its own; not the planes its drawn legs are on, which are hosts ([`Form::hosts_mut`]).
    pub(crate) fn rename_followed(&mut self, to: &dyn Fn(crate::ids::Guid) -> crate::ids::Guid) {
        self.path.iter_mut().for_each(|l| l.rename(to));
        if let Some(f) = &mut self.on_face {
            *f = f.renamed(to);
        }
    }

    /// Whether it has a second profile, drawn or a family's: a Swept Blend.
    pub fn blends(&self) -> bool {
        !self.end.is_empty() || self.end_family.is_some()
    }

    /// The profile families it takes its profiles from, in turn.
    pub fn families(&self) -> impl Iterator<Item = &super::profile::ProfileUse> {
        self.family.iter().chain(&self.end_family)
    }

    /// [`Swept::families`], to change.
    pub fn families_mut(&mut self) -> impl Iterator<Item = &mut super::profile::ProfileUse> {
        self.family.iter_mut().chain(&mut self.end_family)
    }

    /// Its numbers but its lines': its profile families' places and parameters, and its path's drawn legs'.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        self.families().flat_map(super::profile::ProfileUse::exprs).chain(self.path.iter().flat_map(PathLeg::exprs))
    }

    /// [`Swept::exprs`], to change.
    pub fn exprs_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        let families = self.family.iter_mut().chain(&mut self.end_family).flat_map(super::profile::ProfileUse::exprs_mut);
        families.chain(self.path.iter_mut().flat_map(PathLeg::exprs_mut))
    }
}

impl Form {
    /// What it is: an extrusion, a revolve (its sketch has an axis), a Blend (it has a `top`), a Sweep or a Swept Blend (it
    /// has a `sweep`, a Swept Blend a second profile).
    pub fn kind(&self) -> FormKind {
        if !self.code.is_empty() {
            return FormKind::Code;
        }
        match (&self.sweep, self.top.is_empty(), self.revolves()) {
            (Some(s), _, _) if !s.blends() => FormKind::Sweep,
            (Some(_), _, _) => FormKind::SweptBlend,
            (None, false, _) => FormKind::Blend,
            (None, true, true) => FormKind::Revolve,
            (None, true, false) => FormKind::Extrusion,
        }
    }

    /// Every line it holds: its sketch, its top, its profiles, in that order.
    pub fn all_lines(&self) -> impl Iterator<Item = &FormLine> {
        let sweep = self.sweep.iter().flat_map(|s| s.profile.iter().chain(&s.end));
        self.sketch.iter().chain(&self.top).chain(sweep)
    }

    /// [`Form::all_lines`], to change.
    pub fn all_lines_mut(&mut self) -> impl Iterator<Item = &mut FormLine> {
        let sweep = self.sweep.iter_mut().flat_map(|s| s.profile.iter_mut().chain(s.end.iter_mut()));
        self.sketch.iter_mut().chain(self.top.iter_mut()).chain(sweep)
    }

    /// The lines of its sketches a constraint may measure: its sketch (a Blend's base, a sweep's path) and a Blend's top, on
    /// its host plane, and a sweep's profile and a swept blend's second profile, each on its profile plane: what
    /// [`Form::all_lines`] has, in its order.
    pub fn plane_lines(&self) -> impl Iterator<Item = &FormLine> {
        self.all_lines()
    }

    /// Line `k` of [`Form::plane_lines`], to change.
    pub fn plane_line_mut(&mut self, k: usize) -> Option<&mut FormLine> {
        self.all_lines_mut().nth(k)
    }

    /// Line `k` of [`Form::plane_lines`].
    pub fn plane_line(&self, k: usize) -> Option<&FormLine> {
        self.plane_lines().nth(k)
    }

    /// Which group line `k` of [`Form::plane_lines`] is in: 0 its sketch, 1 its top, 2 its (first) profile, 3 a swept
    /// blend's second profile. Vertices join within a group alone; 2 and 3 are on their profile planes
    /// ([`profile_frames`]), the others on its host.
    pub fn plane_group(&self, k: usize) -> usize {
        let (n, top) = (self.sketch.len(), self.top.len());
        let profile = self.sweep.as_ref().map_or(0, |s| s.profile.len());
        if k < n {
            0
        } else if k < n + top {
            1
        } else if k < n + top + profile {
            2
        } else {
            3
        }
    }
}

/// Lines as straight pieces, an arc's [`super::sketch::SEGMENTS`] to a whole turn (`sketch::outline`).
fn drawn<'a>(lines: &'a [FormLine], num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Vec<SketchLine>, String> {
    lines.iter().map(|l| Ok(super::sketch::outline(&l.curve(num)?))).collect()
}

/// The loops a profile's `lines` make, read by `num`, as a sketch's are ([`Form::loops`]): each outline counter-clockwise
/// with its holes clockwise; and each ring's edges' faces, the line each lies along (as [`Form::loops_tagged`]'s). `what` names
/// the profile in what is said.
pub fn profile_loops<'a>(lines: &'a [FormLine], what: &str, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Loops, String> {
    if lines.is_empty() {
        return Err(format!("its {what} has no lines: draw it"));
    }
    if lines.len() > MAX_SKETCH {
        return Err(format!("its {what} has {} lines, more than {MAX_SKETCH}", lines.len()));
    }
    if lines.iter().any(|l| l.axis) {
        return Err(format!("its {what} has an axis line: only a revolve's sketch has one"));
    }
    let lines_drawn = drawn(lines, num).map_err(|e| format!("its {what}: {e}"))?;
    let solved = crate::sketch::solve(&lines_drawn).map_err(|problems| {
        let named: Vec<SketchLine> = lines.iter().map(|l| SketchLine { id: l.id, ..SketchLine::new(P2(0.0, 0.0), P2(1.0, 0.0)) }).collect();
        format!("its {what}: {}", crate::sketch::say(&problems, &crate::sketch::namer(&named)))
    })?;
    let ccw = |ring: Vec<P2>, want: bool| if (crate::geom::area(&ring) > 0.0) == want { ring } else { ring.into_iter().rev().collect() };
    let regions: Vec<Region> = solved
        .regions
        .into_iter()
        .map(|r| Region { outer: ccw(r.outer, true), holes: r.holes.into_iter().map(|h| ccw(h, false)).collect() })
        .collect();
    if regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).map(Vec::len).sum::<usize>() > MAX_RING {
        return Err(format!("its {what} has more than {MAX_RING} corners"));
    }
    let traced = Traced::new(lines.iter().zip(&lines_drawn).enumerate().map(|(i, (l, d))| (line_key(i, l.guid), d.points())));
    let edges = traced.rings(&regions);
    Ok((regions, edges))
}

/// Loops as [`profile_loops`] gives them: its regions, and the line each edge of each ring is of.
pub type Loops = (Vec<Region>, Vec<Vec<FormFace>>);

/// The one loop a Blend's end or a Swept Blend's profile makes, counter-clockwise, and its edges' faces: refused for several
/// or a hole.
pub fn one_loop<'a>(
    lines: &'a [FormLine],
    what: &str,
    num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>,
) -> Result<(Vec<P2>, Vec<FormFace>), String> {
    let (regions, mut edges) = profile_loops(lines, what, num)?;
    Ok((lone(&regions, what)?, edges.pop().unwrap_or_default()))
}

/// The outline `regions` are where they are one loop with no hole, else refused.
fn lone(regions: &[Region], what: &str) -> Result<Vec<P2>, String> {
    match regions {
        [one] if one.holes.is_empty() => Ok(one.outer.clone()),
        _ => Err(format!(
            "its {what} makes {} loops (or a hole): a blend's ends and a swept blend's profiles are one loop each",
            regions.len().max(2)
        )),
    }
}

/// A path, chained: its points in turn (a closed one's first not repeated at its end), whether it closes, and where its
/// profile plane is (Sweep: the middle of its first line drawn; Swept Blend: its start), with the way it runs there.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub points: Vec<P2>,
    pub closed: bool,
    pub at: P2,
    pub way: P2,
    /// The way it runs at its last point: a Swept Blend's end profile plane.
    pub end_way: P2,
    /// The way an open path runs at its two ends: along its line, or its curve's own way there, not along the curve's
    /// first chord. None, a closed one.
    pub ends: Option<[P2; 2]>,
    /// The place in the sketch of the line each segment (from each point to the next) is of.
    pub lines: Vec<usize>,
}

/// `lines` (a sweep's sketch) chained end to end into one path, read by `num`: refused, saying why, where they make no
/// single chain (a gap, a branch, two pieces), where a line has no length, or where it crosses itself.
pub fn path<'a>(lines: &'a [FormLine], num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Result<Path, String> {
    if lines.is_empty() {
        return Err("its path has no lines: draw it (Sketch Path) or pick it (Pick Path)".into());
    }
    if lines.len() > MAX_SKETCH {
        return Err(format!("its path has {} lines, more than {MAX_SKETCH}", lines.len()));
    }
    if lines.iter().any(|l| l.axis) {
        return Err("its path has an axis line: only a revolve's sketch has one".into());
    }
    let curves: Vec<SketchLine> = lines.iter().map(|l| l.curve(num)).collect::<Result<_, _>>().map_err(|e| format!("its path: {e}"))?;
    // A lone circle: a closed path round it.
    if let [one] = curves.as_slice()
        && let crate::curves::Curve::Circle { centre, radius } = &one.curve
    {
        let n = super::fineness::ring(*radius);
        let points: Vec<P2> = (0..n)
            .map(|k| (k as f64 * std::f64::consts::TAU / n as f64).sin_cos())
            .map(|(s, c)| P2(centre.0 + radius * c, centre.1 + radius * s))
            .collect();
        let way = (points[1] - points[0]).unit();
        let lines = vec![0; points.len()];
        let path = Path { at: (points[0] + points[1]) * 0.5, way, end_way: way, points, closed: true, ends: None, lines };
        return checked(path);
    }
    // Each line's chords, start to end.
    let chorded: Vec<SketchLine> = curves.iter().map(super::sketch::chorded).collect();
    // A lone ellipse, or a spline that ends where it starts: a closed path round it.
    if let [one] = chorded.as_slice()
        && let crate::curves::Curve::Poly { points, closed: true, .. } = &one.curve
        && points.len() > 2
    {
        let points = points.clone();
        let (way, at) = ((points[1] - points[0]).unit(), (points[0] + points[1]) * 0.5);
        return checked(Path { at, way, end_way: way, lines: vec![0; points.len()], points, closed: true, ends: None });
    }
    if chorded.iter().any(|c| c.curve.is_closed()) {
        return Err("its path has a circle or an ellipse among other lines: a path is one chain, or one closed curve".into());
    }
    let pieces: Vec<Vec<P2>> = chorded.iter().map(|c| c.curve.points()).collect();
    for (k, p) in pieces.iter().enumerate() {
        let len: f64 = p.windows(2).map(|w| w[0].dist(w[1])).sum();
        if p.len() < 2 || len <= TOL {
            return Err(format!("its path's line {} has no length", k + 1));
        }
    }
    // Ends joined within TOL into vertices; each line one edge between two.
    let mut verts: Vec<P2> = Vec::new();
    let mut vertex = |p: P2| match verts.iter().position(|v| v.dist(p) <= TOL) {
        Some(i) => i,
        None => {
            verts.push(p);
            verts.len() - 1
        }
    };
    let edges: Vec<(usize, usize)> = pieces.iter().map(|p| (vertex(p[0]), vertex(p[p.len() - 1]))).collect();
    if edges.iter().any(|(a, b)| a == b) {
        return Err("its path has a line that ends where it starts: draw a circle for a closed round path".into());
    }
    let (order, closed) = walk(&edges, verts.len(), &|v| format!("({:.0}, {:.0})", verts[v].0, verts[v].1))?;
    let mut points: Vec<P2> = Vec::new();
    let mut of: Vec<usize> = Vec::new();
    let mut first: Option<(P2, P2)> = None;
    for (k, forward) in &order {
        let mut p = pieces[*k].clone();
        if !forward {
            p.reverse();
        }
        if *k == 0 {
            let len: f64 = p.windows(2).map(|w| w[0].dist(w[1])).sum();
            first = Some(along(&p, len / 2.0));
        }
        let skip = usize::from(!points.is_empty());
        of.extend(std::iter::repeat_n(*k, p.len().saturating_sub(1)));
        points.extend(p.into_iter().skip(skip));
        if points.len() > MAX_RING {
            return Err(format!("its path has more than {MAX_RING} points"));
        }
    }
    if closed {
        points.pop();
    }
    let (at, way) = first.unwrap_or((points[0], P2(1.0, 0.0)));
    let n = points.len();
    let end_way = if closed { (points[1] - points[0]).unit() } else { (points[n - 1] - points[n - 2]).unit() };
    // A curve's own tangent where the path starts or ends on one.
    let tangent = |k: usize, p: P2, chord: P2| match curves.get(k).map(|c| &c.curve) {
        // The arc's own way at an end is its chord turned by half its sweep.
        Some(crate::curves::Curve::Poly { points: ends, arcs, closed: false }) => match (ends.as_slice(), arcs.first()) {
            ([a, b], Some(turn)) if *turn != 0.0 => {
                let half = if p.dist(*a) <= p.dist(*b) { -turn / 2.0 } else { turn / 2.0 };
                let (sin, cos) = half.to_radians().sin_cos();
                let d = (*b - *a).unit();
                let t = P2(d.0 * cos - d.1 * sin, d.0 * sin + d.1 * cos);
                if t.dot(chord) < 0.0 { t * -1.0 } else { t }
            }
            _ => chord,
        },
        Some(c @ (crate::curves::Curve::Ellipse { .. } | crate::curves::Curve::Spline { .. } | crate::curves::Curve::Fit { .. })) => {
            let (from, to) = c.domain();
            let t = c.tangent(if p.dist(c.start()) <= p.dist(c.end()) { from } else { to });
            match t.dot(chord) {
                d if d > 0.5 => t,
                d if d < -0.5 => t * -1.0,
                // Points of it at one place leave it no way of its own there.
                _ => chord,
            }
        }
        _ => chord,
    };
    let ends = match (closed, order.first(), order.last()) {
        (false, Some((a, _)), Some((b, _))) => {
            Some([tangent(*a, points[0], (points[1] - points[0]).unit()), tangent(*b, points[n - 1], end_way)])
        }
        _ => None,
    };
    checked(Path { points, closed, at, way, end_way, ends, lines: of })
}

/// `edges` (each from one vertex of `count` to another) walked end to end as one chain, each line once: their order, each with
/// whether it is walked forward, and whether they close. Line 1 as drawn sets the way. Refused where they branch (`at` naming
/// the vertex) or are in pieces.
pub(super) fn walk(
    edges: &[(usize, usize)],
    count: usize,
    at_vertex: &dyn Fn(usize) -> String,
) -> Result<(Vec<(usize, bool)>, bool), String> {
    let mut degree = vec![0usize; count];
    for (a, b) in edges {
        degree[*a] += 1;
        degree[*b] += 1;
    }
    if let Some(v) = degree.iter().position(|d| *d > 2) {
        return Err(format!("its path branches at {}: a path is one chain, each line joined to at most one at each end", at_vertex(v)));
    }
    let ends: Vec<usize> = (0..count).filter(|v| degree[*v] == 1).collect();
    let closed = ends.is_empty();
    if !closed && ends.len() != 2 {
        return Err("its path is in pieces: join its lines end to end into one chain".into());
    }
    // Walk from an end (closed: line 1's start), every line once.
    let start = if closed { edges[0].0 } else { ends[0] };
    let mut used = vec![false; edges.len()];
    let mut order: Vec<(usize, bool)> = Vec::new();
    let mut at = start;
    while let Some(k) = (0..edges.len()).find(|k| !used[*k] && (edges[*k].0 == at || edges[*k].1 == at)) {
        used[k] = true;
        let forward = edges[k].0 == at;
        order.push((k, forward));
        at = if forward { edges[k].1 } else { edges[k].0 };
        if closed && order.len() > 1 && at == start {
            break;
        }
    }
    if used.iter().any(|u| !u) {
        return Err("its path is in pieces: join its lines end to end into one chain".into());
    }
    // Line 1 as drawn sets the way: walked backwards, the whole path is turned round.
    if order.iter().find(|(k, _)| *k == 0).is_some_and(|(_, f)| !*f) {
        order.reverse();
        order.iter_mut().for_each(|o| o.1 = !o.1);
    }
    Ok((order, closed))
}

/// The point `d` along polyline `p` and the way it runs there.
fn along(p: &[P2], d: f64) -> (P2, P2) {
    let mut left = d;
    for w in p.windows(2) {
        let len = w[0].dist(w[1]);
        if left <= len || len <= 0.0 {
            let t = if len > 0.0 { left / len } else { 0.0 };
            return (w[0] + (w[1] - w[0]) * t, (w[1] - w[0]).unit());
        }
        left -= len;
    }
    let n = p.len();
    (p[n - 1], (p[n - 1] - p[n - 2]).unit())
}

/// `path` refused where two of its segments not next to each other cross or touch.
fn checked(path: Path) -> Result<Path, String> {
    let p = &path.points;
    let n = p.len();
    let segs = if path.closed { n } else { n - 1 };
    if segs > MAX_RING {
        return Err(format!("its path has more than {MAX_RING} points"));
    }
    for i in 0..segs {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if a.dist(b) <= 1e-9 {
            return Err("its path has a segment of no length".into());
        }
        for j in i + 2..segs {
            if path.closed && i == 0 && j == segs - 1 {
                continue;
            }
            let (c, d) = (p[j], p[(j + 1) % n]);
            if touch(a, b, c, d) {
                return Err(format!("its path crosses itself near ({:.0}, {:.0})", a.0, a.1));
            }
        }
    }
    Ok(path)
}

/// Whether segments `ab` and `cd` cross or touch (within a micron).
fn touch(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0)) {
        return true;
    }
    crate::geom::dist_to_segment(a, c, d) < 1e-3
        || crate::geom::dist_to_segment(b, c, d) < 1e-3
        || crate::geom::dist_to_segment(c, a, b) < 1e-3
        || crate::geom::dist_to_segment(d, a, b) < 1e-3
}

/// The plane a profile is drawn on where a path drawn on `host` runs `way` through `at`: x to the right looking along the
/// path, y the host's normal, origin on the path, its normal back along it.
pub fn profile_frame(host: &Frame, at: P2, way: P2) -> Frame {
    let x = host.dir(P2(way.1, -way.0));
    let y = host.z;
    Frame { origin: host.point(at, 0.0), x, y, z: cross(x, y) }
}

/// Each loop of `a` and `b` (counter-clockwise rings) with as many corners, paired in turn, as a Blend's sides join them:
/// each starts at its corner nearest the angle (about its middle, from +x) of `a`'s corner at the least angle, `b`'s moved
/// on by `twist`; rings of one count pair corner to corner, others are walked together by the shorter diagonal, a corner of
/// one repeated while the other's run past it (a fan), so every corner of each is kept and none is added.
pub fn mapped(a: &[P2], b: &[P2], twist: i32) -> (Vec<P2>, Vec<P2>) {
    // Each ring without a corner repeated (a loop solved may close on its first corner again).
    let single = |ring: &[P2]| -> Vec<P2> {
        let mut out: Vec<P2> = Vec::with_capacity(ring.len());
        for p in ring {
            if out.last().is_none_or(|q| q.dist(*p) > 1e-9) {
                out.push(*p);
            }
        }
        while out.len() > 1 && out.first().zip(out.last()).is_some_and(|(f, l)| f.dist(*l) <= 1e-9) {
            out.pop();
        }
        out
    };
    let (a, b) = (&single(a)[..], &single(b)[..]);
    let angle = |ring: &[P2], p: P2| {
        let c = middle(ring);
        (p.1 - c.1).atan2(p.0 - c.0).rem_euclid(std::f64::consts::TAU)
    };
    let a0 = (0..a.len()).min_by(|i, j| angle(a, a[*i]).total_cmp(&angle(a, a[*j]))).unwrap_or(0);
    let want = a.get(a0).map_or(0.0, |p| angle(a, *p));
    let gap = |x: f64| {
        let d = (x - want).rem_euclid(std::f64::consts::TAU);
        d.min(std::f64::consts::TAU - d)
    };
    let b0 = (0..b.len()).min_by(|i, j| gap(angle(b, b[*i])).total_cmp(&gap(angle(b, b[*j])))).unwrap_or(0);
    let b0 = if b.is_empty() { 0 } else { (b0 as i64 + i64::from(twist)).rem_euclid(b.len() as i64) as usize };
    let ra: Vec<P2> = (0..a.len()).map(|k| a[(a0 + k) % a.len()]).collect();
    let rb: Vec<P2> = (0..b.len()).map(|k| b[(b0 + k) % b.len()]).collect();
    if ra.len() == rb.len() || ra.is_empty() || rb.is_empty() {
        return (ra, rb);
    }
    // Walked together, each step moving on round one of them: the one whose next corner is nearer, by its angle about its
    // own ring's middle, to the other's corner (the shortest diagonal, measured as turns rather than lengths, so a ring off
    // the other's middle, as a swept blend's round end low in its square start, is paired side to side and doesn't fold).
    // A corner of one is held while the other moves on, so a side joins a corner of one to a run of the other's (a fan),
    // and no corner is added to either.
    let tau = std::f64::consts::TAU;
    let turns = |ring: &[P2], from: f64| -> Vec<f64> {
        let mut out: Vec<f64> = ring.iter().map(|p| from + (angle(ring, *p) - from).rem_euclid(tau)).collect();
        // Its first corner is where it starts, whatever the rounding.
        if let Some(first) = out.first_mut() {
            *first = from;
        }
        out.push(from + tau);
        out
    };
    let alpha = angle(&ra, ra[0]);
    let beta = alpha + (angle(&rb, rb[0]) - alpha + std::f64::consts::PI).rem_euclid(tau) - std::f64::consts::PI;
    let (ta, tb) = (turns(&ra, alpha), turns(&rb, beta));
    let (n, m) = (ra.len(), rb.len());
    let (mut i, mut j) = (0, 0);
    let (mut oa, mut ob) = (vec![ra[0]], vec![rb[0]]);
    while i < n || j < m {
        let step_a = i < n && (j >= m || (ta[i + 1] - tb[j]).abs() <= (ta[i] - tb[j + 1]).abs());
        if step_a {
            i += 1;
        } else {
            j += 1;
        }
        if i >= n && j >= m {
            break;
        }
        let pair = (ra[i % n], rb[j % m]);
        // A pair again (both rings back at their first corners) closes the walk: no side between a pair and itself.
        if (pair.0.dist(ra[0]) <= 1e-9 && pair.1.dist(rb[0]) <= 1e-9)
            || oa.last().zip(ob.last()).is_some_and(|(x, y)| *x == pair.0 && *y == pair.1)
        {
            continue;
        }
        oa.push(pair.0);
        ob.push(pair.1);
    }
    (oa, ob)
}

/// Rings `a` and `b` of one profile at two sizes, paired line to line, by the line each of their edges is of: a line's corners
/// with the same line's, an arc cut into as many chords in one as in the other. None where the two aren't the same lines in
/// the same turn (one is flipped, say), which [`mapped`] then pairs.
fn line_to_line((a, la): (&[P2], &[FormFace]), (b, lb): (&[P2], &[FormFace])) -> Option<(Vec<P2>, Vec<P2>)> {
    // Each line's run of points, its last the next's first; from a corner between two lines.
    let runs = |ring: &[P2], of: &[FormFace]| -> Option<Vec<(FormFace, Vec<P2>)>> {
        let n = ring.len();
        if n < 3 || of.len() != n || of.iter().any(|k| !matches!(k, FormFace::Side { .. } | FormFace::Edge(_))) {
            return None;
        }
        let first = (0..n).find(|i| of[*i] != of[(i + n - 1) % n])?;
        let mut out: Vec<(FormFace, Vec<P2>)> = Vec::new();
        for k in 0..n {
            let i = (first + k) % n;
            match out.last_mut() {
                Some((key, pts)) if *key == of[i] => pts.push(ring[(i + 1) % n]),
                _ => out.push((of[i].clone(), vec![ring[i], ring[(i + 1) % n]])),
            }
        }
        Some(out)
    };
    let (ra, mut rb) = (runs(a, la)?, runs(b, lb)?);
    if ra.len() != rb.len() {
        return None;
    }
    let from = rb.iter().position(|(k, _)| *k == ra[0].0)?;
    rb.rotate_left(from);
    if ra.iter().zip(&rb).any(|(x, y)| x.0 != y.0) {
        return None;
    }
    // `p` in `n` parts: as it is where it has that many, else evenly along it.
    let parted = |p: &[P2], n: usize| -> Vec<P2> {
        if p.len() == n + 1 {
            return p[..n].to_vec();
        }
        let len: f64 = p.windows(2).map(|w| w[0].dist(w[1])).sum();
        (0..n).map(|k| if k == 0 { p[0] } else { along(p, len * k as f64 / n as f64).0 }).collect()
    };
    let (mut oa, mut ob) = (Vec::new(), Vec::new());
    for ((_, x), (_, y)) in ra.iter().zip(&rb) {
        let n = x.len().max(y.len()) - 1;
        oa.extend(parted(x, n));
        ob.extend(parted(y, n));
    }
    Some((oa, ob))
}

/// A ring's middle: its corners' mean.
fn middle(ring: &[P2]) -> P2 {
    let n = ring.len().max(1) as f64;
    let s = ring.iter().fold(P2(0.0, 0.0), |s, p| s + *p);
    s * (1.0 / n)
}

/// A cap of closed `ring` (counter-clockwise), as triangles of its corners: cut into ears, or, where corners lie on a line
/// (a Blend's rings take each other's), by the constrained triangulation, its points taken back to the ring's.
fn cap(ring: &[P2]) -> Result<Vec<[usize; 3]>, String> {
    if let Ok(tris) = super::cap(ring) {
        return Ok(tris);
    }
    let t = crate::triangulation::constrained(ring, &[], &[], &[]).map_err(|e| format!("its profile can't be capped: {e}"))?;
    let nearest = |p: P2| (0..ring.len()).min_by(|i, j| ring[*i].dist(p).total_cmp(&ring[*j].dist(p))).unwrap_or(0);
    let index: Vec<usize> = t.points.iter().map(|p| nearest(*p)).collect();
    let tris: Vec<[usize; 3]> =
        t.triangles.iter().map(|[a, b, c]| [index[*a], index[*b], index[*c]]).filter(|[a, b, c]| a != b && b != c && a != c).collect();
    if tris.is_empty() {
        return Err("its profile crosses itself".into());
    }
    Ok(tris)
}

/// Triangles of a closed solid turned out by its signed volume; refused where it has none, or is too big.
fn closed(mut tris: Vec<[P3; 3]>) -> Result<Vec<[P3; 3]>, String> {
    if tris.len() > super::MAX_TRIANGLES {
        return Err(format!("it would be more than {} triangles", super::MAX_TRIANGLES));
    }
    if tris.iter().flatten().flatten().any(|x| !x.is_finite() || x.abs() > crate::model::MAX_COORD) {
        return Err("it reaches past where the model may go".into());
    }
    let volume: f64 = tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c))).sum::<f64>() / 6.0;
    if !volume.is_finite() || volume.abs() < 1.0 {
        return Err("it has no volume".into());
    }
    if volume < 0.0 {
        tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Ok(tris)
}

/// The faces of closed `ring`'s edges by their ends, `keys` one per edge, to look [`mapped`]'s pairs up by: a top's
/// as the sides it alone makes ([`FormFace::TopSide`]), its lines' that have a GUID; the rest [`FormFace::All`].
struct Edges(std::collections::HashMap<[u64; 4], FormFace>);

impl Edges {
    fn of(ring: &[P2], keys: &[FormFace], top: bool) -> Edges {
        let key = |k: Option<&FormFace>| match (k, top) {
            (Some(FormFace::Side { line, .. }), true) => FormFace::TopSide(*line),
            (Some(k), false) => k.clone(),
            _ => FormFace::All,
        };
        Edges(crate::geom::ring_edges(ring).enumerate().map(|(i, (a, b))| (Edges::bits(a, b), key(keys.get(i)))).collect())
    }

    fn bits(a: P2, b: P2) -> [u64; 4] {
        [a.0.to_bits(), a.1.to_bits(), b.0.to_bits(), b.1.to_bits()]
    }

    /// The face of the edge from `a` to `b`; [`FormFace::All`] for one the ring hasn't.
    fn key(&self, a: P2, b: P2) -> FormFace {
        self.0.get(&Edges::bits(a, b)).cloned().unwrap_or(FormFace::All)
    }
}

/// The face of the side between the `i`th corners of mapped rings `ra` and `rb` and the next: the first's edge there (a Blend's
/// base, a Swept Blend's first profile), or where its corner is held, the second's.
fn mapped_key(ra: &[P2], rb: &[P2], i: usize, edges: &[Edges; 2]) -> FormFace {
    let j = (i + 1) % ra.len().max(1);
    match (ra.get(i), ra.get(j), rb.get(i), rb.get(j)) {
        (Some(a), Some(b), _, _) if a != b => edges[0].key(*a, *b),
        (_, _, Some(a), Some(b)) => edges[1].key(*a, *b),
        _ => FormFace::All,
    }
}

/// `tris` and their `tags` less those with no area (the tags kept in step).
fn kept(tris: Vec<[P3; 3]>, tags: Vec<u32>) -> (Vec<[P3; 3]>, Vec<u32>) {
    tris.into_iter().zip(tags).filter(|(t, _)| area3(t) > 1e-6).unzip()
}

/// A closed solid's mesh: `tris` turned out ([`closed`]), each its tag, numbered in `table`.
fn solid(tris: Vec<[P3; 3]>, tags: Vec<u32>, table: Table) -> Result<Mesh, String> {
    let (tris, faces) = kept(tris, tags);
    let tris = closed(tris)?;
    Ok(Mesh { caps: tris.len(), tris, faces, keys: table.keys })
}

/// Rings `a` (at `from`) and `b` (at `to`) of a Blend on `frame`, mapped ([`mapped`]): its triangles, turned out. Each is
/// tagged: the base [`FormFace::Start`], the top [`FormFace::End`], a side by `keys`, each ring's edges' faces, as
/// [`mapped_key`] finds it.
pub fn blend([a, b]: [&[P2]; 2], keys: &[Vec<FormFace>; 2], (from, to): (f64, f64), twist: i32, frame: &Frame) -> Result<Mesh, String> {
    let (ra, rb) = mapped(a, b, twist);
    if ra.len() > MAX_RING {
        return Err(format!("its ends together have more than {MAX_RING} corners"));
    }
    let base: Vec<P3> = ra.iter().map(|p| frame.point(*p, from)).collect();
    let top: Vec<P3> = rb.iter().map(|p| frame.point(*p, to)).collect();
    let mut table = Table::default();
    let (start, end) = (table.id(FormFace::Start), table.id(FormFace::End));
    let mut tris = Vec::new();
    let mut tags = Vec::new();
    for [x, y, z] in cap(&ra)? {
        tris.push([base[x], base[z], base[y]]);
        tags.push(start);
    }
    for [x, y, z] in cap(&rb)? {
        tris.push([top[x], top[y], top[z]]);
        tags.push(end);
    }
    let edges = [Edges::of(a, &keys[0], false), Edges::of(b, &keys[1], true)];
    bands(&mut tris, &mut tags, &[base, top], false, &mut |_, i| table.id(mapped_key(&ra, &rb, i, &edges)));
    solid(tris, tags, table)
}

/// Each quad between ring `k` and ring `k + 1` of `rings` (all of one count) as two triangles; `wrap`, the last back to the
/// first. Each quad's two tagged `tag(k, i)`, `i` its first corner.
fn bands(tris: &mut Vec<[P3; 3]>, tags: &mut Vec<u32>, rings: &[Vec<P3>], wrap: bool, tag: &mut dyn FnMut(usize, usize) -> u32) {
    let n = rings.len();
    let steps = if wrap { n } else { n.saturating_sub(1) };
    for k in 0..steps {
        let (r0, r1) = (&rings[k], &rings[(k + 1) % n]);
        let m = r0.len().min(r1.len());
        for i in 0..m {
            let j = (i + 1) % m;
            tris.push([r0[i], r0[j], r1[j]]);
            tris.push([r0[i], r1[j], r1[i]]);
            let t = tag(k, i);
            tags.extend([t, t]);
        }
    }
}

fn area3([a, b, c]: &[P3; 3]) -> f64 {
    let n = cross(sub(*b, *a), sub(*c, *a));
    dot(n, n).sqrt() / 2.0
}

/// Where each point of a path's profile goes: its point, the way its x runs (mitred, so as long as it must be) and its y.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Station {
    pub(super) at: P3,
    pub(super) x: P3,
    pub(super) y: P3,
}

/// The run a profile is carried along: where each point puts it, how far along the path it is (0 at the start, 1 at an open
/// path's end), whether the last goes on to the first, and the GUID of the line or leg each segment is of (none, untold).
struct Run {
    stations: Vec<Station>,
    parts: Vec<f64>,
    closed: bool,
    along: Vec<Option<crate::ids::Guid>>,
}

impl Run {
    /// `route`, for a profile whose rings of points are `rings`, each as it is at the start and at the end, corner for corner
    /// (a Sweep's the same at both): refused where it would fold over itself, a point of it going back along the path between
    /// two stations.
    fn new(route: &Route, along: Vec<Option<crate::ids::Guid>>, rings: &[[&[P2]; 2]]) -> Result<Run, String> {
        let stations = route.stations()?;
        let n = stations.len();
        let far = |a: P3, b: P3| dot(sub(a, b), sub(a, b)).sqrt();
        let total: f64 = stations.windows(2).map(|w| far(w[0].at, w[1].at)).sum();
        let mut gone = 0.0;
        // The ends exactly 0 and 1 (a sum of chords rounds), so a corner held by one ring stays one point there.
        let parts: Vec<f64> = (0..n)
            .map(|k| {
                if k > 0 {
                    gone += far(stations[k].at, stations[k - 1].at);
                }
                match k {
                    0 => 0.0,
                    k if k + 1 == n => 1.0,
                    _ if total > 0.0 => gone / total,
                    _ => 0.0,
                }
            })
            .collect();
        for i in 0..route.legs.len() {
            let (a, b) = (&stations[i], &stations[(i + 1) % n]);
            let way = sub(b.at, a.at);
            let len = dot(way, way).sqrt();
            let (ta, tb) = (parts[i], parts[(i + 1) % n]);
            for (p, q) in rings.iter().flat_map(|[p, q]| p.iter().zip(q.iter())) {
                if dot(sub(placed(b, between(*p, *q, tb)), placed(a, between(*p, *q, ta))), way) < -1e-6 * len {
                    return Err(format!(
                        "its profile is too big for the path's bend near ({:.0}, {:.0}, {:.0}): it would fold over itself",
                        b.at[0], b.at[1], b.at[2]
                    ));
                }
            }
        }
        Ok(Run { stations, parts, closed: route.closed, along })
    }
}

/// The point `t` of the way from `p` to `q`: each of them exactly at 0 and 1.
fn between(p: P2, q: P2, t: f64) -> P2 {
    p * (1.0 - t) + q * t
}

fn placed(s: &Station, q: P2) -> P3 {
    add(add(s.at, mul(s.x, q.0)), mul(s.y, q.1))
}

/// What a sweep covers seen from above: its outline (counter-clockwise) and, round a closed path, its hole (clockwise).
pub type Plan = (Vec<P2>, Vec<Vec<P2>>);

/// A form's mesh (its triangles, tagged) and, where it has one, what it covers seen from above.
pub type Built = (Mesh, Option<Plan>);

/// The [`Plan`] of a path through `st`, `rings` the corners of the profile's outlines at each station: along a level path the
/// band between the corners farthest to each side, else all its segments cover together. None where neither is one outline.
fn plan(st: &[Station], rings: &[Vec<P3>], closed: bool) -> Option<Plan> {
    band(st, rings, closed).or_else(|| shadow(rings, closed))
}

/// The band [`plan`] is along a level path, whichever way the profile stands; none where the path isn't level.
fn band(st: &[Station], rings: &[Vec<P3>], closed: bool) -> Option<Plan> {
    let flat = |p: P3| P2(p[0], p[1]);
    let first = st.first()?;
    // Every station's plane is upright, so its corners lie on one line seen from above, along whichever of the profile's axes
    // isn't upright: the same one all the way, as a level path carries the profile without tipping it.
    let by_x = flat(first.x).length() >= flat(first.y).length();
    let (mut left, mut right) = (Vec::with_capacity(st.len()), Vec::with_capacity(st.len()));
    for (s, ring) in st.iter().zip(rings) {
        let (x, y) = (flat(s.x), flat(s.y));
        if (x.0 * y.1 - x.1 * y.0).abs() > 1e-9 {
            return None;
        }
        let (side, at) = (if by_x { x } else { y }, flat(s.at));
        let across = |p: &P2| (*p - at).0 * side.0 + (*p - at).1 * side.1;
        left.push(ring.iter().map(|p| flat(*p)).min_by(|a, b| across(a).total_cmp(&across(b)))?);
        right.push(ring.iter().map(|p| flat(*p)).max_by(|a, b| across(a).total_cmp(&across(b)))?);
    }
    let ccw = |ring: Vec<P2>, want: bool| if (crate::geom::area(&ring) > 0.0) == want { ring } else { ring.into_iter().rev().collect() };
    if closed {
        let (a, b) = (crate::geom::area(&left).abs(), crate::geom::area(&right).abs());
        let (outer, inner) = if a > b { (left, right) } else { (right, left) };
        return Some((ccw(outer, true), vec![ccw(inner, false)]));
    }
    right.extend(left.into_iter().rev());
    Some((ccw(right, true), Vec::new()))
}

/// What the segments between `rings` cover seen from above, taken together: the [`plan`] of a path that rises.
fn shadow(rings: &[Vec<P3>], closed: bool) -> Option<Plan> {
    let next = rings.iter().skip(1).chain(rings.first().filter(|_| closed));
    let segments: Vec<Vec<P2>> = (rings.iter().zip(next))
        .map(|(a, b)| crate::geom::hull(a.iter().chain(b).map(|p| P2(p[0], p[1])).collect()))
        .filter(|h| h.len() >= 3)
        .collect();
    let mut pieces = crate::stairs::joined(&segments);
    let mut loops = if pieces.len() == 1 { pieces.pop()?.into_iter() } else { return None };
    Some((loops.next()?, loops.collect()))
}

/// A Sweep: `profile` (in the profile plane's axes) carried along `run`, its triangles turned out, and
/// what it covers seen from above. Each triangle is tagged: the cap at the path's start [`FormFace::Start`], at its
/// end [`FormFace::End`], a side its profile edge's face (`edges`, each ring's as [`profile_loops`] gives them) `along` its
/// path line's (`along`, the GUID of the line each path segment is of; none, untold).
fn sweep((regions, edges): (&[Region], &[Vec<FormFace>]), run: &Run) -> Result<(Mesh, Option<Plan>), String> {
    let rings: Vec<&Vec<P2>> = rings(regions).collect();
    let (st, along) = (&run.stations, &run.along);
    let count = st.len() * rings.iter().map(|r| r.len()).sum::<usize>();
    if count * 2 > super::MAX_TRIANGLES {
        return Err(format!("it would be more than {} triangles", super::MAX_TRIANGLES));
    }
    let mut table = Table::default();
    let mut tris = Vec::new();
    let mut tags = Vec::new();
    for (r, ring) in rings.iter().enumerate() {
        let along_st: Vec<Vec<P3>> = st.iter().map(|s| ring.iter().map(|q| placed(s, *q)).collect()).collect();
        let edges = edges.get(r);
        bands(&mut tris, &mut tags, &along_st, run.closed, &mut |k, i| {
            let key = edges.and_then(|e| e.get(i)).cloned().unwrap_or(FormFace::All);
            table.id(key.along(along.get(k).copied().flatten()))
        });
    }
    if !run.closed {
        let (first, last) = (&st[0], &st[st.len() - 1]);
        let (start, end) = (table.id(FormFace::Start), table.id(FormFace::End));
        for (points, caps) in super::caps(regions)? {
            for [a, b, c] in caps {
                let (pa, pb, pc) = (points[a], points[b], points[c]);
                tris.push([placed(first, pa), placed(first, pc), placed(first, pb)]);
                tris.push([placed(last, pa), placed(last, pb), placed(last, pc)]);
                tags.extend([start, end]);
            }
        }
    }
    let outer = |s: &Station| regions.iter().flat_map(|r| &r.outer).map(|q| placed(s, *q)).collect();
    let plan = plan(st, &st.iter().map(outer).collect::<Vec<Vec<P3>>>(), run.closed);
    Ok((solid(tris, tags, table)?, plan))
}

/// One straight run of a sweep, for an element that works its ends out itself (a wall sweep, [`crate::walls::sweeps`]):
/// `regions` (in the profile plane's axes) carried from `a` to `b`, the profile's y along `up` and its x along `xa` at the
/// start and `xb` at the end, each a vector in the plane its end is cut in (square to the run, of length 1; mitred, longer,
/// as [`stations`] makes it). Its triangles, turned out.
pub(crate) fn sweep_run(regions: &[Region], (a, xa): (P3, P3), (b, xb): (P3, P3), up: P3) -> Result<Vec<[P3; 3]>, String> {
    sweep_frames(regions, &[(a, xa), (b, xb)], up)
}

/// Carry a profile through all the frames of a wall sweep. Only the two ends are capped.
pub(crate) fn sweep_frames(regions: &[Region], frames: &[(P3, P3)], up: P3) -> Result<Vec<[P3; 3]>, String> {
    let frames: Vec<_> = frames.iter().map(|&(at, x)| (at, x, up)).collect();
    sweep_cut(regions, &frames)
}

/// [`sweep_frames`] where each frame has a y of its own too, as a run up a slope needs: its ends' cuts lean, so its profile's
/// axes are sheared into each.
pub(crate) fn sweep_cut(regions: &[Region], frames: &[(P3, P3, P3)]) -> Result<Vec<[P3; 3]>, String> {
    if frames.len() < 2 {
        return Err("a sweep needs two ends".into());
    }
    let st: Vec<_> = frames.iter().map(|&(at, x, y)| Station { at, x, y }).collect();
    let last = &st[st.len() - 1];
    let rings: Vec<&Vec<P2>> = regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).collect();
    if 2 * st.len() * rings.iter().map(|r| r.len()).sum::<usize>() > super::MAX_TRIANGLES {
        return Err(format!("it would be more than {} triangles", super::MAX_TRIANGLES));
    }
    let mut tris = Vec::new();
    for ring in &rings {
        let along: Vec<Vec<P3>> = st.iter().map(|s| ring.iter().map(|q| placed(s, *q)).collect()).collect();
        // A wall sweep's run: no face keys to tag.
        bands(&mut tris, &mut Vec::new(), &along, false, &mut |_, _| 0);
    }
    for (points, caps) in super::caps(regions)? {
        for [i, j, k] in caps {
            let (pa, pb, pc) = (points[i], points[j], points[k]);
            tris.push([placed(&st[0], pa), placed(&st[0], pc), placed(&st[0], pb)]);
            tris.push([placed(last, pa), placed(last, pb), placed(last, pc)]);
        }
    }
    closed(tris.into_iter().filter(|t| area3(t) > 1e-6).collect())
}

/// Every ring of `regions`: each outline, then its holes.
fn rings(regions: &[Region]) -> impl Iterator<Item = &Vec<P2>> {
    regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
}

/// A Swept Blend: profile `a` at `run`'s start turning into `b` at its end (each one loop, in its profile plane's axes,
/// their corners as [`mapped`] pairs them, `ra` and `rb`), its triangles turned out. Each is tagged as a Blend's are, a side of the first
/// profile's `along` the path's line ([`sweep`]'s `along`).
fn swept_blend(
    [a, b]: [&[P2]; 2],
    keys: &[Vec<FormFace>; 2],
    (ra, rb): (Vec<P2>, Vec<P2>),
    run: &Run,
) -> Result<(Mesh, Option<Plan>), String> {
    if run.closed {
        return Err("its path closes, and a swept blend needs two ends, one for each profile: leave a line or an edge out".into());
    }
    let (st, along) = (&run.stations, &run.along);
    if st.len() * ra.len() * 2 > super::MAX_TRIANGLES {
        return Err(format!("it would be more than {} triangles", super::MAX_TRIANGLES));
    }
    let mut rings = Vec::with_capacity(st.len());
    for (s, t) in st.iter().zip(&run.parts) {
        let local: Vec<P2> = ra.iter().zip(&rb).map(|(x, y)| between(*x, *y, *t)).collect();
        rings.push(local.iter().map(|q| placed(s, *q)).collect::<Vec<P3>>());
    }
    let mut table = Table::default();
    let (start, end) = (table.id(FormFace::Start), table.id(FormFace::End));
    let edges = [Edges::of(a, &keys[0], false), Edges::of(b, &keys[1], true)];
    let mut tris = Vec::new();
    let mut tags = Vec::new();
    bands(&mut tris, &mut tags, &rings, false, &mut |k, i| {
        table.id(mapped_key(&ra, &rb, i, &edges).along(along.get(k).copied().flatten()))
    });
    let (first, last) = (&st[0], &st[st.len() - 1]);
    for [x, y, z] in cap(&ra)? {
        tris.push([placed(first, ra[x]), placed(first, ra[z]), placed(first, ra[y])]);
        tags.push(start);
    }
    for [x, y, z] in cap(&rb)? {
        tris.push([placed(last, rb[x]), placed(last, rb[y]), placed(last, rb[z])]);
        tags.push(end);
    }
    let plan = plan(st, &rings, false);
    Ok((solid(tris, tags, table)?, plan))
}

/// Form `form`'s triangles when it is a Blend, a Sweep or a Swept Blend (none for another kind), on `host`, its numbers
/// read by `num`. `route` is its path worked out already, where it is of legs (`sweep.path`). `given` is each of its profiles
/// worked out already, a profile family's (`sweep.family`, `sweep.end_family`), in place of its lines.
pub(crate) fn build<'a>(
    form: &'a Form,
    host: &Frame,
    route: Option<&Route>,
    num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>,
    [given, given_end]: [Option<Loops>; 2],
) -> Result<Option<Built>, String> {
    let made = match form.kind() {
        FormKind::Extrusion | FormKind::Revolve | FormKind::Code => return Ok(None),
        FormKind::Blend => {
            let (base, kb) = one_loop(&form.sketch, "base", num)?;
            let (top, kt) = one_loop(&form.top, "top", num)?;
            let (from, to) = (num(&form.from)?, num(&form.to)?);
            if (to - from).abs() <= TOL {
                return Err(format!("its ends are at one place: first end {from}, second end {to}"));
            }
            (blend([&base, &top], &[kb, kt], (from, to), form.twist, host)?, None)
        }
        FormKind::Sweep => {
            let p = if route.is_none() { Some(path(&form.sketch, num)?) } else { None };
            let (regions, edges) = match given {
                // A profile family's: its edges have no keys of their own here.
                Some((regions, _)) => (regions, Vec::new()),
                None => {
                    let profile = form.sweep.as_ref().map(|s| s.profile.as_slice()).unwrap_or_default();
                    profile_loops(profile, "profile", num)?
                }
            };
            let outlines: Vec<[&[P2]; 2]> = rings(&regions).map(|r| [r.as_slice(); 2]).collect();
            let run = run_of(form, host, (p.as_ref(), route), &outlines)?;
            sweep((&regions, &edges), &run)?
        }
        FormKind::SweptBlend => {
            let p = if route.is_none() { Some(path(&form.sketch, num)?) } else { None };
            let (profile, end) = form.sweep.as_ref().map(|s| (s.profile.as_slice(), s.end.as_slice())).unwrap_or_default();
            // A profile family's: its edges have no keys of their own here, but say how the two pair.
            let mut one = |given: Option<Loops>, lines: &'a [FormLine], what: &str| match given {
                Some((regions, mut edges)) => Ok::<_, String>((lone(&regions, what)?, Vec::new(), edges.pop().unwrap_or_default())),
                None => one_loop(lines, what, num).map(|(ring, keys)| (ring, keys, Vec::new())),
            };
            let (first, kf, lf) = one(given, profile, "first profile")?;
            let (last, kl, ll) = one(given_end, end, "second profile")?;
            let pairs = if form.twist == 0 { line_to_line((&first, &lf), (&last, &ll)) } else { None };
            let pairs = pairs.unwrap_or_else(|| mapped(&first, &last, form.twist));
            if pairs.0.len() > MAX_RING {
                return Err(format!("its profiles together have more than {MAX_RING} corners"));
            }
            let run = run_of(form, host, (p.as_ref(), route), &[[&pairs.0, &pairs.1]])?;
            swept_blend([&first, &last], &[kf, kl], pairs, &run)?
        }
    };
    Ok(Some(made))
}

/// The run a profile of `outlines` takes along `form`'s path: its legs' (`route`), or its sketch's on `host`.
fn run_of(form: &Form, host: &Frame, (path, route): (Option<&Path>, Option<&Route>), outlines: &[[&[P2]; 2]]) -> Result<Run, String> {
    if let Some(r) = route {
        let along = r.legs.iter().map(|k| form.legs().get(*k).map(|l| l.guid).filter(|g| !g.is_nil())).collect();
        return Run::new(r, along, outlines);
    }
    let p = path.ok_or("it has no path")?;
    Run::new(&Route::flat(p, host), path_lines(form, p), outlines)
}

/// The GUID of the line of `form`'s sketch each segment of its path `p` is of (none, a line without one).
fn path_lines(form: &Form, p: &Path) -> Vec<Option<crate::ids::Guid>> {
    p.lines.iter().map(|k| form.sketch.get(*k).map(|l| l.guid).filter(|g| !g.is_nil())).collect()
}

/// The profile planes of form `form` on `host` as numbers `num` read it: a Sweep's one, a Swept Blend's two (start, end);
/// none for another kind or a path that doesn't chain.
pub fn profile_frames<'a>(form: &'a Form, host: &Frame, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Vec<Frame> {
    let Ok(p) = path(&form.sketch, num) else { return Vec::new() };
    match form.kind() {
        FormKind::Sweep => vec![profile_frame(host, p.at, p.way)],
        FormKind::SweptBlend => {
            let n = p.points.len();
            vec![profile_frame(host, p.points[0], (p.points[1] - p.points[0]).unit()), profile_frame(host, p.points[n - 1], p.end_way)]
        }
        _ => Vec::new(),
    }
}

/// `v` cut to the twist a form keeps: Edit Vertices' Twist Right and Left.
pub const MAX_TWIST: i32 = 10_000;

/// Why a form's fields can't make one form, if they can't: a `top` with a `sweep`, either with an axis,
/// a twist too big.
pub fn check_kind(form: &Form) -> Result<(), String> {
    if !form.top.is_empty() && form.sweep.is_some() {
        return Err("it has a `top` (a blend's) and a `sweep` (a sweep's profile): a form is one of them".into());
    }
    if (!form.top.is_empty() || form.sweep.is_some()) && form.revolves() {
        return Err("a blend or a sweep has no axis line: only a revolve's sketch has one".into());
    }
    if (!form.top.is_empty() || form.sweep.is_some()) && !form.mesh.is_empty() {
        return Err("a `mesh` is as it is: it takes no `top` or `sweep`".into());
    }
    if !form.code.is_empty() {
        if !form.top.is_empty() || form.sweep.is_some() || form.revolves() || !form.mesh.is_empty() || form.twist != 0 {
            return Err("its `code` makes its shape: it takes no `sketch`, `top`, `sweep`, `axis`, `mesh` or `twist`".into());
        }
        if form.code.len() > super::code::MAX_CODE {
            return Err(format!("its code is {} bytes; it may be {}", form.code.len(), super::code::MAX_CODE));
        }
        if !form.paint.is_empty() {
            return Err("its code says each shape's material: it takes no `paint`".into());
        }
    }
    if let Some(s) = &form.sweep {
        if s.family.is_some() && !s.profile.is_empty() {
            return Err("its profile is a profile family's (`sweep.family`) or its own `sweep.profile` lines, one of them".into());
        }
        if s.end_family.is_some() && !s.end.is_empty() {
            return Err("its second profile is a profile family's (`sweep.end_family`) or its own `sweep.end` lines, one of them".into());
        }
        if s.on_face.is_some() && s.path.is_empty() {
            return Err("`sweep.on_face` is for a path that follows edges (`sweep.path`)".into());
        }
        if !s.path.is_empty() && !form.sketch.is_empty() {
            return Err("its path is its `sketch` or its `sweep.path`, one of them".into());
        }
    }
    if form.twist.abs() > MAX_TWIST {
        return Err(format!("its twist is {}; it may be up to {MAX_TWIST} either way", form.twist));
    }
    if form.twist != 0 && !matches!(form.kind(), FormKind::Blend | FormKind::SweptBlend) {
        return Err("only a blend or a swept blend twists".into());
    }
    let lines = form.top.len() + form.sweep.as_ref().map_or(0, |s| s.profile.len() + s.end.len());
    if lines > 2 * MAX_SKETCH {
        return Err(format!("its top and profiles have {lines} lines, more than {}", 2 * MAX_SKETCH));
    }
    Ok(())
}
