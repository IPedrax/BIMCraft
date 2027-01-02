//! A family's forms as exact solids, read from their recipe: an extrusion or a revolve of a profile whose arcs and circles
//! stay arcs and circles, less the forms that cut it. What an IFC4 file writes in place of a form's triangles
//! ([`crate::ifc`]): `IfcExtrudedAreaSolid` and `IfcRevolvedAreaSolid`, holes through an extrusion as holes of its
//! profile, and any other cut as a boolean difference. A Sweep is one of them for each line and arc of its path, cut by a
//! plane where two lines meet at a corner ([`sweeps`]).
//!
//! The triangles are built exactly as [`super::MeshKernel`] builds them, bit for bit; the exact solid goes alongside. A form
//! that isn't one of those (a Blend, a Swept Blend, Model by Code, a mesh, a Sweep [`sweeps`] can't follow) or is cut by one
//! has none, nor has an array's item, nor any form of a family its nested families cut: they are written as their triangles,
//! as before. A nested family's solids go where its instance stands, and where each item of an array of it does, through every level of
//! nesting, as its triangles do ([`super::nested`]); an adaptive family's pieces have none.

use super::groups::Item;
use super::kernel::{FormKernel, MeshCutter, MeshKernel};
use super::nested::within_built;
use super::sketch::{FormLine, chorded};
use super::{Expr, Family, Form, Node, Piece, Val, drill, forms::FormKind, number};
use crate::csg;
use crate::geom::{self, P2, Region};
use crate::model::TOL;
use crate::view3d::{P3, add, cross, dot, mul, sub};
use crate::walls::{Axis, sweep_through};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

mod sweeps;

/// One side of a profile's loop: from `start` to the next side's start (the last back to the first), straight, or along
/// the arc through `mid`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub start: P2,
    pub mid: Option<P2>,
}

/// A closed loop of sides.
pub type Loop = Vec<Edge>;

/// An outline and the holes in it, each a loop: the outline counter-clockwise, its holes clockwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub outer: Loop,
    pub holes: Vec<Loop>,
}

/// The plane a profile lies on, in the family's axes: its point `(u, v)` is `origin + u x + v y`. `x` and `y` are a unit
/// long and square to each other; they may turn either way about their normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub origin: P3,
    pub x: P3,
    pub y: P3,
}

/// How a profile makes a solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Swept `depth` along `along` (a unit long, square to the profile's plane).
    Extrude { along: P3, depth: f64 },
    /// Turned `angle` radians about the line through `point` along `dir` (in the profile's plane, a unit long),
    /// right-handed: counter-clockwise looking back down `dir`.
    Revolve { point: P2, dir: P2, angle: f64 },
}

/// A cut by a plane through `at`: what lies past it along `out` (a unit long) is taken away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub at: P3,
    pub out: P3,
}

/// A profile swept or turned, less what each of `clips` takes: one solid. Only a Sweep's lines have clips, at their corners.
#[derive(Clone, Debug, PartialEq)]
pub struct Swept {
    pub place: Place,
    pub profile: Profile,
    pub motion: Motion,
    pub clips: Vec<Clip>,
}

/// An exact solid: `body` less each of `minus`, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Exact {
    pub body: Swept,
    pub minus: Vec<Swept>,
}

/// A piece and, where it has one, its exact solids (a profile of several loops makes several).
pub type Solid = (Piece, Option<Vec<Exact>>);

/// A void's triangles and, where it has them, its exact solids, one a loop of its profile.
pub type Void = (Vec<[P3; 3]>, Option<Vec<Swept>>);

/// Steps the containment checks of one form's holes may take: past it, a hole stays a boolean difference.
const MAX_CHECKS: usize = 4_000_000;
/// How far an exact arc may stray from the line a containment check draws it with, mm.
const SAG: f64 = 0.05;
/// How far apart two ends may lie and still be one plane's, mm.
const END_TOL: f64 = 1e-6;
/// Ring edges times sketch lines one form's profile is traced back with: past it, the form is written as triangles.
const MAX_TRACE: usize = 2_000_000;

/// Whether `off`, mm, from a line or a circle at most `scale` mm from the origin is on it: the loops' corners are the chords'
/// own points, so only rounding, never a corner the solver welded to another, a chord's sag or a refit, passes.
fn fits(off: f64, scale: f64) -> bool {
    off <= 1e-6 + 1e-9 * scale
}

/// What [`ExactKernel`] builds: the piece, as the mesh kernel builds it, and its exact solids while it has them.
pub(super) struct Built {
    piece: Piece,
    exact: Option<Vec<Exact>>,
}

impl AsRef<Piece> for Built {
    fn as_ref(&self) -> &Piece {
        &self.piece
    }
}

impl From<Built> for Piece {
    fn from(b: Built) -> Piece {
        b.piece
    }
}

/// The mesh kernel, with each form's exact solid alongside its triangles.
pub(super) struct ExactKernel;

impl FormKernel for ExactKernel {
    type Solid = Built;
    type Cutter = (MeshCutter, Option<Vec<Swept>>);

    fn form<'a>(
        &self,
        family: &'a Family,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Vec<Built>, String> {
        let pieces = MeshKernel.form(family, form, values, read)?;
        // An extrusion makes a solid of each outline of its profile, in their order; what makes one of them all has them all.
        // A form's code has none.
        let bodies = swept(family, form, values, read);
        let exact: Vec<Option<Vec<Exact>>> = match bodies {
            Some(bodies) if pieces.len() == 1 => vec![Some(bodies.into_iter().map(Exact::whole).collect())],
            Some(bodies) if pieces.len() == bodies.len() => bodies.into_iter().map(|b| Some(vec![Exact::whole(b)])).collect(),
            _ => vec![None; pieces.len()],
        };
        Ok(pieces.into_iter().zip(exact).map(|(piece, exact)| Built { piece, exact }).collect())
    }

    /// An array's items are written as triangles.
    fn copies(&self, solids: Vec<Built>, items: &[Item]) -> Result<Vec<Built>, String> {
        let pieces = MeshKernel.copies(solids.into_iter().map(Piece::from).collect(), items)?;
        Ok(pieces.into_iter().map(|piece| Built { piece, exact: None }).collect())
    }

    fn moved_cutters(&self, cutters: &[Self::Cutter], items: &[Item]) -> Result<Vec<Self::Cutter>, String> {
        let mut moved = Vec::new();
        within_built(cutters.iter().map(|(c, _)| c.tris.len()).sum(), items.len())?;
        for item in items {
            for (cutter, _) in cutters {
                let at = MeshKernel.moved_cutters(std::slice::from_ref(cutter), std::slice::from_ref(item))?;
                moved.extend(at.into_iter().map(|c| (c, None)));
            }
        }
        Ok(moved)
    }

    fn cutter(&self, form: &Form, solid: Built) -> Self::Cutter {
        let tools = solid.exact.as_ref().and_then(|e| bodies(e));
        (MeshKernel.cutter(form, solid.piece), tools)
    }

    fn solid_cutter(&self, form: &Form, solid: &Built) -> Self::Cutter {
        (MeshKernel.solid_cutter(form, &solid.piece), solid.exact.as_ref().and_then(|e| bodies(e)))
    }

    fn drill<'c>(
        &self,
        solid: &mut Built,
        form: (usize, usize),
        cutters: impl Iterator<Item = (usize, &'c Self::Cutter)>,
        profiles: &mut drill::Profiles<'_, '_>,
    ) -> bool
    where
        Self::Cutter: 'c,
    {
        let cutters: Vec<_> = cutters.collect();
        let bounds = csg::bounds(&solid.piece.tris);
        if !MeshKernel.drill(&mut solid.piece, form, cutters.iter().map(|(i, (mesh, _))| (*i, mesh)), profiles) {
            return false;
        }
        for (_, (mesh, tools)) in &cutters {
            if !csg::bounds_miss(bounds, mesh.bounds) {
                solid.less(tools.as_deref());
            }
        }
        true
    }

    fn cut_mesh(&self, solid: &mut Built, cutter: &MeshCutter, budget: &mut csg::Meter) -> Result<(), String> {
        solid.cut(cutter, None, budget)
    }

    fn cut(&self, solid: &mut Built, (mesh, tools): &Self::Cutter, budget: &mut csg::Meter) -> Result<(), String> {
        solid.cut(mesh, tools.as_deref(), budget)
    }
}

impl Built {
    /// Its triangles less `mesh`'s, and its exact solids less `tools`, the same cutter's (none: it has none).
    fn cut(&mut self, mesh: &MeshCutter, tools: Option<&[Swept]>, budget: &mut csg::Meter) -> Result<(), String> {
        // With no exact solid left to follow the cut, it is the mesh kernel's alone.
        if self.exact.is_none() {
            return MeshKernel.cut(&mut self.piece, mesh, budget);
        }
        let before = self.piece.tris.clone();
        MeshKernel.cut(&mut self.piece, mesh, budget)?;
        // A cut that takes nothing away leaves the exact solid as it is, as it leaves the triangles.
        if self.piece.tris != before {
            self.less(tools);
        }
        Ok(())
    }

    /// Its exact solids less `tools`: none left where the cutter has none.
    fn less(&mut self, tools: Option<&[Swept]>) {
        match (&mut self.exact, tools) {
            (Some(exact), Some(tools)) => {
                for e in exact.iter_mut() {
                    e.minus.extend(tools.iter().filter(|t| !misses(&e.body, t)).cloned());
                }
            }
            _ => self.exact = None,
        }
    }
}

/// The solids of a cutter that hasn't been cut itself: none where it has.
fn bodies(exact: &[Exact]) -> Option<Vec<Swept>> {
    exact.iter().map(|e| e.minus.is_empty().then(|| e.body.clone())).collect()
}

impl Family {
    /// [`Family::pieces_at`], each piece with its exact solids where it has them: what IFC4 writes. The pieces are those
    /// [`Family::pieces_at`] builds, bit for bit, and so are its errors. Its nested instances' pieces have theirs, where
    /// each instance stands; an adaptive family's have none.
    pub(crate) fn solids_at(
        &self,
        values: &BTreeMap<String, Val>,
        placement: Option<&crate::adaptive::Placement>,
    ) -> Result<Vec<Solid>, String> {
        self.solids_metered(values, placement, &mut super::nested::Meter::default())
    }

    /// [`Family::solids_at`], its nested instances' builds counted by `meter`, shared by the whole tree, as
    /// [`Family::pieces_metered`] counts them.
    pub(super) fn solids_metered(
        &self,
        values: &BTreeMap<String, Val>,
        placement: Option<&crate::adaptive::Placement>,
        meter: &mut super::nested::Meter,
    ) -> Result<Vec<Solid>, String> {
        let flexed = self.flexed(values).map_err(|e| e.to_string())?;
        // What its nested families cut is written as triangles.
        if flexed.has_nested_cutters() {
            return Ok(self.pieces_metered(values, placement, meter)?.into_iter().map(|p| (p, None)).collect());
        }
        let (repeats, cuts) = (flexed.repeats(values)?, &mut csg::Meter::default());
        let built = flexed.build_solids(&ExactKernel, values, &mut HashMap::new(), cuts, &repeats, &[])?;
        let mut out: Vec<Solid> = built
            .into_iter()
            .filter_map(|(i, b)| {
                // One solid of several cut away whole has no exact difference to write; nor has one with more cuts, its corners'
                // planes too, than the import is sure to make.
                let mut checks = MAX_CHECKS;
                let exact = b.exact.filter(|e| e.len() == 1 || e.iter().all(|e| e.left(&mut checks)));
                let exact = exact.map(|e| e.into_iter().map(Exact::drilled).collect::<Vec<_>>());
                let exact = exact.filter(|e| e.iter().all(|e| e.minus.len() + e.body.clips.len() <= csg::MAX_CUTS));
                flexed.finished(i, b.piece, values).map(|p| (p, exact))
            })
            .collect();
        out.extend(flexed.nested_solids(values, meter)?);
        if let Some(definition) = &self.adaptive {
            out.extend(definition.evaluate(values, placement.unwrap_or(&definition.preview)).pieces().into_iter().map(|p| (p, None)));
        }
        Ok(out)
    }

    /// [`Family::host_voids`], each void's triangles (the same, bit for bit) with its exact solids where it has them: one a
    /// loop of its profile, of a form that makes one piece and is an extrusion or a revolve of lines and arcs. What IFC4
    /// writes as a door's or a window's opening.
    pub(crate) fn host_void_solids(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Void>, String> {
        if !self.category.hosted() || !self.forms.iter().any(|f| f.void && f.cuts().host()) {
            return Ok(Vec::new());
        }
        let (origin_y, wall) = (self.origin()[1], super::wall_of(values));
        let f = self.flexed(values).map_err(|e| e.to_string())?;
        let repeats = f.repeats(values)?;
        let mut read = HashMap::new();
        let mut out = Vec::new();
        for i in (0..f.forms.len()).filter(|i| f.forms[*i].void && f.forms[*i].cuts().host()) {
            let failed = |e: String| format!("form {}: {e}", i + 1);
            let pieces = f.solids(i, values, &repeats, &mut read).map_err(|e| failed(e.to_string()))?;
            // An array's items are triangles, as a component's are; so is a sweep's opening: a body of swept solids takes no
            // cut one.
            let exact = if repeats.contains_key(&f.forms[i].guid) || f.forms[i].kind() == FormKind::Sweep {
                None
            } else {
                let mut built = ExactKernel.form(&f, &f.forms[i], values, &mut read).map_err(|e| failed(e.to_string()))?;
                if built.len() == 1 { built.pop().and_then(|b| b.exact).and_then(|e| bodies(&e)) } else { None }
            };
            for piece in pieces {
                if super::Shape::of(i, true, &piece.tris).is_some_and(|s| s.reaches_wall(origin_y, wall)) {
                    out.push((piece.tris, exact.clone()));
                }
            }
        }
        Ok(out)
    }
}

/// Form `form`'s exact solids, one a loop of its profile (a Sweep's, one a loop for each line and arc of its path): none for
/// what isn't an extrusion, a revolve or a Sweep, or whose profile can't be read back as its lines and arcs.
fn swept<'a>(
    family: &'a Family,
    form: &'a Form,
    values: &BTreeMap<String, Val>,
    read: &mut HashMap<&'a str, Result<Node, String>>,
) -> Option<Vec<Swept>> {
    let kind = form.kind();
    if !form.code.is_empty() || !form.mesh.is_empty() || !matches!(kind, FormKind::Extrusion | FormKind::Revolve | FormKind::Sweep) {
        return None;
    }
    let mut num = |e: &'a Expr| number(e, values, read);
    let frame = family.frame(&form.host).ok()?;
    let square = |a: P3, b: P3| (dot(a, b) - if a == b { 1.0 } else { 0.0 }).abs() < 1e-9;
    let (x, y, z) = (frame.x, frame.y, frame.z);
    if !(square(x, x) && square(y, y) && square(z, z) && square(x, y) && square(x, z) && square(y, z)) {
        return None;
    }
    if kind == FormKind::Sweep {
        let given = match form.sweep.as_ref().and_then(|s| s.family.as_ref()) {
            Some(u) => Some(family.used_profile_exact(u, values)?),
            None => None,
        };
        return sweeps::solids(form, &frame, &mut num, given);
    }
    let regions = form.loops(&mut num).ok()?;
    let profiles = profiles(&traced(form.boundary(), &mut num)?, &regions)?;
    let (from, to) = (num(&form.from).ok()?, num(&form.to).ok()?);
    if to <= from {
        return None;
    }
    let sweeps = match form.axis_ends() {
        None => {
            let place = Place { origin: frame.point(P2(0.0, 0.0), from), x, y };
            let motion = Motion::Extrude { along: z, depth: to - from };
            profiles.into_iter().map(|profile| Swept { place, profile, motion, clips: Vec::new() }).collect()
        }
        Some([p, q]) => {
            let (p, q) = (P2(num(&p[0]).ok()?, num(&p[1]).ok()?), P2(num(&q[0]).ok()?, num(&q[1]).ok()?));
            if p.dist(q) < 1e-6 || to - from > 360.0 {
                return None;
            }
            let dir = (q - p).unit();
            // Its profile where the turn starts: the plane turned `from` about the axis.
            let (o, u) = (frame.point(p, 0.0), frame.dir(dir));
            let t = from.to_radians();
            let place = Place { origin: add(o, turned(sub(frame.origin, o), u, t)), x: turned(x, u, t), y: turned(y, u, t) };
            let motion = Motion::Revolve { point: p, dir, angle: (to - from).to_radians().min(TAU) };
            profiles.into_iter().map(|profile| Swept { place, profile, motion, clips: Vec::new() }).collect()
        }
    };
    Some(sweeps)
}

/// `v` turned `t` radians about unit `u`, right-handed.
fn turned(v: P3, u: P3, t: f64) -> P3 {
    let (s, c) = t.sin_cos();
    add(add(mul(v, c), mul(cross(u, v), s)), mul(u, dot(u, v) * (1.0 - c)))
}

/// `sketch`'s lines as they were chorded, to find a loop's edges on: none where one is neither a line, an arc nor a circle.
fn traced<'a>(sketch: impl Iterator<Item = &'a FormLine>, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Option<Vec<Traced>> {
    let mut lines = Vec::new();
    for l in sketch {
        let drawn = l.curve(num).ok()?;
        let circle = match &drawn.curve {
            crate::curves::Curve::Poly { points, arcs, closed: false } if points.len() == 2 && arcs.first().is_some_and(|t| *t != 0.0) => {
                let ax = Axis::new(points[0], points[1], arcs[0]);
                Some((ax.centre()?, ax.radius()?))
            }
            crate::curves::Curve::Circle { centre, radius } => Some((*centre, *radius)),
            crate::curves::Curve::Poly { arcs, .. } if arcs.iter().any(|t| *t != 0.0) => return None,
            crate::curves::Curve::Poly { .. } => None,
            _ => return None,
        };
        let pts = chorded(&drawn).points();
        let lo = pts.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
        let hi = pts.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
        lines.push(Traced { pts, circle, lo: lo - P2(TOL, TOL), hi: hi + P2(TOL, TOL) });
    }
    Some(lines)
}

/// Each of `regions` (the loops the sketch `lines` were traced from makes, its arcs in chords) as its lines and arcs: each edge
/// of a loop is found on the line it was chorded from, and the chords of one arc or circle joined back into it. None where an
/// edge lies on none.
fn profiles(lines: &[Traced], regions: &[Region]) -> Option<Vec<Profile>> {
    let edges: usize = regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).map(Vec::len).sum();
    if edges.saturating_mul(lines.len()) > MAX_TRACE {
        return None;
    }
    regions
        .iter()
        .map(|r| {
            Some(Profile {
                outer: exact_loop(&r.outer, lines)?,
                holes: r.holes.iter().map(|h| exact_loop(h, lines)).collect::<Option<_>>()?,
            })
        })
        .collect()
}

/// A profile line as it was chorded: the points it was drawn through, an arc's or circle's centre and radius, and the box
/// round it.
struct Traced {
    pts: Vec<P2>,
    circle: Option<(P2, f64)>,
    lo: P2,
    hi: P2,
}

impl Traced {
    /// How far the edge from `a` to `b` strays from it, at its ends and its middle.
    fn off(&self, a: P2, b: P2) -> f64 {
        let inside = |p: P2| p.0 >= self.lo.0 && p.0 <= self.hi.0 && p.1 >= self.lo.1 && p.1 <= self.hi.1;
        if !inside(a) || !inside(b) {
            return f64::INFINITY;
        }
        let d = |q: P2| self.pts.windows(2).map(|w| geom::dist_to_segment(q, w[0], w[1])).fold(f64::INFINITY, f64::min);
        d(a).max(d(b)).max(d((a + b) * 0.5))
    }
}

/// `ring` (a loop of chords) as sides on `lines`: a run of chords of one arc or circle, one arc through its ends; a whole
/// circle, two. None where an edge lies along no line, or a run's corners stray from their circle.
fn exact_loop(ring: &[P2], lines: &[Traced]) -> Option<Loop> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    let owner: Vec<usize> = geom::ring_edges(ring)
        .map(|(a, b)| {
            let (best, off) = lines.iter().enumerate().map(|(i, l)| (i, l.off(a, b))).min_by(|x, y| x.1.total_cmp(&y.1))?;
            fits(off, a.0.abs().max(a.1.abs())).then_some(best)
        })
        .collect::<Option<_>>()?;
    let curved = |k: usize| lines[owner[k % n]].circle.is_some();
    // Start at a side that begins a run: a straight one, or one of another line than the side before it.
    let start = (0..n).find(|&k| !curved(k) || owner[k] != owner[(k + n - 1) % n]);
    let mut runs: Vec<(usize, usize)> = Vec::new();
    match start {
        // A loop all of one circle: two halves.
        None => runs.extend([(0, n / 2), (n / 2, n - n / 2)]),
        Some(s) => {
            let mut k = 0;
            while k < n {
                let first = (s + k) % n;
                let mut len = 1;
                if curved(first) {
                    while len < n && owner[(first + len) % n] == owner[first] {
                        len += 1;
                    }
                }
                runs.push((first, len));
                k += len;
            }
        }
    }
    let mut out = Vec::with_capacity(runs.len());
    for (first, len) in runs {
        let a = ring[first];
        let Some((c, r)) = lines[owner[first]].circle.filter(|_| curved(first)) else {
            out.push(Edge { start: a, mid: None });
            continue;
        };
        let b = ring[(first + len) % n];
        let corners = (0..=len).map(|k| ring[(first + k) % n]);
        if corners.clone().any(|p| !fits((p.dist(c) - r).abs(), r.max(c.0.abs()).max(c.1.abs()))) {
            return None;
        }
        let angle = |p: P2| (p.1 - c.1).atan2(p.0 - c.0);
        let (a0, a1) = (angle(a), angle(ring[(first + 1) % n]));
        let step = (a1 - a0 + PI).rem_euclid(TAU) - PI;
        let span = if step > 0.0 { (angle(b) - a0).rem_euclid(TAU) } else { -(a0 - angle(b)).rem_euclid(TAU) };
        // A run that ends where it starts goes all round a circle in a loop that goes on past it (two loops pinched at a
        // point): no arc of one side, so no exact profile. A loop all of one circle is the halves above.
        if span.abs() < 1e-12 {
            return None;
        }
        let m = a0 + span / 2.0;
        out.push(Edge { start: a, mid: Some(c + P2(m.cos(), m.sin()) * r) });
    }
    Some(out)
}

impl Edge {
    /// The arc it runs along to `end`: its centre, its radius, the angle it starts at and how far it turns (radians,
    /// counter-clockwise positive). None for a straight one, or a middle in line with its ends.
    pub fn arc(&self, end: P2) -> Option<(P2, f64, f64, f64)> {
        let sweep = sweep_through(self.start, self.mid?, end);
        Axis::new(self.start, end, sweep).arc()
    }
}

/// `l` reversed: the same sides, the other way round.
fn reversed(l: &Loop) -> Loop {
    let n = l.len();
    (0..n).rev().map(|i| Edge { start: l[(i + 1) % n].start, mid: l[i].mid }).collect()
}

/// `l` as a polyline, its arcs within [`SAG`]: what containment is checked on.
fn drawn(l: &Loop) -> Vec<P2> {
    let mut out = Vec::new();
    for (i, e) in l.iter().enumerate() {
        out.push(e.start);
        let end = l[(i + 1) % l.len()].start;
        if let Some((c, r, a0, sweep)) = e.arc(end) {
            let step = if r > SAG { 2.0 * (1.0 - SAG / r).acos() } else { PI };
            let k = ((sweep.abs() / step).ceil() as usize).clamp(1, 4096);
            out.extend((1..k).map(|j| a0 + sweep * j as f64 / k as f64).map(|t| c + P2(t.cos(), t.sin()) * r));
        }
    }
    out
}

/// The signed area of `l` and its first moments about the axes: positive counter-clockwise. What the tests measure solids by.
#[cfg(test)]
fn moments(l: &Loop) -> (f64, P2) {
    let (mut a, mut m) = (0.0, P2(0.0, 0.0));
    for (i, e) in l.iter().enumerate() {
        let (p, q) = (e.start, l[(i + 1) % l.len()].start);
        let x = p.cross(q);
        a += x / 2.0;
        m = m + (p + q) * (x / 6.0);
        // An arc adds the segment between it and its chord, signed as it turns.
        if let Some((c, r, a0, t)) = e.arc(q) {
            let seg = r * r / 2.0 * (t - t.sin());
            let bisector = a0 + t / 2.0;
            let d = if (t - t.sin()).abs() > 1e-15 { 4.0 * r * (t / 2.0).sin().powi(3) / (3.0 * (t - t.sin())) } else { r };
            a += seg;
            m = m + (c + P2(bisector.cos(), bisector.sin()) * d) * seg;
        }
    }
    (a, m)
}

#[cfg(test)]
impl Profile {
    /// Its area and its first moments about its plane's axes.
    pub fn moments(&self) -> (f64, P2) {
        let (a, m) = moments(&self.outer);
        let s = a.signum();
        self.holes.iter().map(moments).fold((a * s, m * s), |(a, m), (h, hm)| {
            let s = -h.signum();
            (a + h * s, m + hm * s)
        })
    }
}

/// `v` taken by the linear map whose columns are `axes`.
fn mapped(v: P3, axes: &[P3; 3]) -> P3 {
    std::array::from_fn(|i| v[0] * axes[0][i] + v[1] * axes[1][i] + v[2] * axes[2][i])
}

impl Swept {
    /// It where axes `axes` (the images of the family's x, y and z, a unit long and square to each other) put the family's
    /// axes at `origin`: its point `p` at `origin + p₀ axes₀ + p₁ axes₁ + p₂ axes₂`. Its profile is the same; its plane and
    /// its sweep go with the axes. Where they are a mirror image (a mirrored component, a door flipped one way but not the
    /// other), a turn goes the other way round its axis, so the solid is the mirror image of the one it was: a right-handed
    /// turn reflected is a left-handed one, which is a right-handed turn about the axis reversed.
    pub fn placed(&self, origin: P3, axes: [P3; 3]) -> Swept {
        let p = &self.place;
        let place = Place { origin: add(origin, mapped(p.origin, &axes)), x: mapped(p.x, &axes), y: mapped(p.y, &axes) };
        let motion = match self.motion {
            Motion::Extrude { along, depth } => Motion::Extrude { along: mapped(along, &axes), depth },
            Motion::Revolve { point, dir, angle } => {
                let flips = dot(cross(axes[0], axes[1]), axes[2]) < 0.0;
                Motion::Revolve { point, dir: if flips { P2(-dir.0 + 0.0, -dir.1 + 0.0) } else { dir }, angle }
            }
        };
        let clips = self.clips.iter().map(|c| Clip { at: add(origin, mapped(c.at, &axes)), out: mapped(c.out, &axes) }).collect();
        Swept { place, profile: self.profile.clone(), motion, clips }
    }

    /// Points on its boundary, its arcs and its turn within [`SAG`]: what its box is measured by.
    #[cfg(test)]
    pub fn sampled(&self) -> Vec<P3> {
        let rings: Vec<Vec<P2>> = std::iter::once(&self.profile.outer).chain(&self.profile.holes).map(drawn).collect();
        let flat: Vec<P3> = rings.iter().flatten().map(|q| self.at(*q)).collect();
        match self.motion {
            Motion::Extrude { along, depth } => flat
                .iter()
                .flat_map(|p| {
                    let (from, to) = self.reaches(*p, along, depth);
                    [add(*p, mul(along, from)), add(*p, mul(along, to))]
                })
                .collect(),
            Motion::Revolve { point, dir, angle } => {
                let (o, u) = (self.at(point), add(mul(self.place.x, dir.0), mul(self.place.y, dir.1)));
                let k = 720;
                (0..=k)
                    .flat_map(|j| {
                        let t = angle * j as f64 / k as f64;
                        flat.iter().map(move |p| add(o, turned(sub(*p, o), u, t)))
                    })
                    .collect()
            }
        }
    }

    /// Its volume: the area swept along, or turned about its axis by the centre of its area (Pappus).
    #[cfg(test)]
    pub fn volume(&self) -> f64 {
        let (area, m) = self.profile.moments();
        match self.motion {
            // Its clips leave it as long, on the whole, as it is through the centre of its area.
            Motion::Extrude { along, depth } => {
                let (from, to) = self.reaches(self.at(m * (1.0 / area)), along, depth);
                area * (to - from)
            }
            Motion::Revolve { point, dir, angle } => ((m - point * area).dot(dir.perp())).abs() * angle,
        }
    }

    /// From where to where an extrusion `depth` `along` runs through `p`, on its profile's plane, its clips taken.
    fn reaches(&self, p: P3, along: P3, depth: f64) -> (f64, f64) {
        self.clips.iter().fold((0.0, depth), |(from, to), c| {
            let (rate, off) = (dot(along, c.out), dot(sub(c.at, p), c.out));
            match rate {
                r if r > 0.0 => (from, to.min(off / r)),
                r if r < 0.0 => (from.max(off / r), to),
                _ => (from, to),
            }
        })
    }

    /// The direction `p` of its profile's plane in the family's axes.
    fn along(&self, p: P2) -> P3 {
        add(mul(self.place.x, p.0), mul(self.place.y, p.1))
    }

    /// The point `(u, v)` of its profile in the family's axes.
    fn at(&self, p: P2) -> P3 {
        add(self.place.origin, add(mul(self.place.x, p.0), mul(self.place.y, p.1)))
    }

    /// Its box in the family's axes, an arc's whole circle and what its clips take in it: none for a revolve, which this doesn't bound.
    fn bounds(&self) -> Option<(P3, P3)> {
        let Motion::Extrude { along, depth } = self.motion else { return None };
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let l = &self.profile.outer;
        for (i, e) in l.iter().enumerate() {
            let mut pts = vec![e.start];
            if let Some((c, r, ..)) = e.arc(l[(i + 1) % l.len()].start) {
                pts.extend([c + P2(-r, -r), c + P2(r, -r), c + P2(r, r), c + P2(-r, r)]);
            }
            for p in pts {
                for q in [self.at(p), add(self.at(p), mul(along, depth))] {
                    for k in 0..3 {
                        lo[k] = lo[k].min(q[k]);
                        hi[k] = hi[k].max(q[k]);
                    }
                }
            }
        }
        Some((lo, hi))
    }
}

/// Whether `tool` lies clear of `body`, by their boxes: a cut it can't make.
fn misses(body: &Swept, tool: &Swept) -> bool {
    match (body.bounds(), tool.bounds()) {
        (Some((a0, a1)), Some((b0, b1))) => (0..3).any(|k| a1[k] < b0[k] - TOL || b1[k] < a0[k] - TOL),
        _ => false,
    }
}

impl Exact {
    /// It placed by `axes` at `origin` ([`Swept::placed`]): its body and each of its cuts.
    pub fn placed(&self, origin: P3, axes: [P3; 3]) -> Exact {
        Exact { body: self.body.placed(origin, axes), minus: self.minus.iter().map(|t| t.placed(origin, axes)).collect() }
    }

    /// `body`, with nothing cut from it.
    fn whole(body: Swept) -> Exact {
        Exact { body, minus: Vec::new() }
    }

    /// Its volume, where it has no cut to make: none where it has.
    #[cfg(test)]
    pub fn volume(&self) -> Option<f64> {
        self.minus.is_empty().then(|| self.body.volume())
    }

    /// It with each extrusion that cuts right through its extrusion, along it, as a hole of its profile: one that clears
    /// its outline and the other holes. The rest stay cuts, in their order.
    pub fn drilled(mut self) -> Exact {
        let mut checks = MAX_CHECKS;
        let minus = std::mem::take(&mut self.minus);
        for tool in minus {
            if !self.drill(&tool, &mut checks) {
                self.minus.push(tool);
            }
        }
        self
    }

    /// Whether `tool` is dealt with, within `checks`: a hole of its profile now, or clear of it.
    fn drill(&mut self, tool: &Swept, checks: &mut usize) -> bool {
        let (Motion::Extrude { along, depth }, Motion::Extrude { along: by, depth: deep }) = (self.body.motion, tool.motion) else {
            return false;
        };
        let cos = dot(along, by);
        if !tool.profile.holes.is_empty() || !tool.clips.is_empty() || (cos.abs() - 1.0).abs() > 1e-12 {
            return false;
        }
        // Its loop in the body's plane, and how far along the body it runs.
        let b = &self.body.place;
        let local = |p: P2| {
            let d = sub(tool.at(p), b.origin);
            (P2(dot(d, b.x), dot(d, b.y)), dot(d, along))
        };
        let Some(first) = tool.profile.outer.first() else { return false };
        let (_, h) = local(first.start);
        let ends = [h, h + deep * cos];
        let (lo, hi) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        if lo > END_TOL || hi < depth - END_TOL {
            return false;
        }
        let mut hole: Loop = Vec::with_capacity(tool.profile.outer.len());
        for e in &tool.profile.outer {
            let (start, t) = local(e.start);
            if (t - h).abs() > END_TOL {
                return false;
            }
            hole.push(Edge { start, mid: e.mid.map(|m| local(m).0) });
        }
        let ring = drawn(&hole);
        if geom::area(&ring) > 0.0 {
            hole = reversed(&hole);
        }
        let outer = drawn(&self.body.profile.outer);
        let holes: Vec<Vec<P2>> = self.body.profile.holes.iter().map(drawn).collect();
        let work = ring.len().saturating_mul(outer.len() + holes.iter().map(Vec::len).sum::<usize>());
        if work > *checks {
            return false;
        }
        *checks -= work;
        let Some(&at) = ring.first() else { return false };
        if rings_meet(&outer, &ring) {
            return false;
        }
        let inside = |a: &[P2], b: &[P2]| b.first().is_some_and(|p| geom::contains(a, *p));
        if !geom::contains(&outer, at) {
            // Beside it, it takes nothing away: another outline's hole. Round it, it takes all of it, which stays a cut.
            return !inside(&ring, &outer);
        }
        if holes.iter().any(|h| geom::contains(h, at) || inside(&ring, h) || rings_meet(h, &ring)) {
            return false;
        }
        self.body.profile.holes.push(hole);
        true
    }
}

/// Whether two boundaries cross, or come within [`TOL`] of each other.
fn rings_meet(a: &[P2], b: &[P2]) -> bool {
    geom::ring_edges(a).any(|(p, q)| {
        geom::ring_edges(b).any(|(r, s)| {
            geom::crossing(p, q, r, s).is_some()
                || geom::dist_to_segment(p, r, s) <= TOL
                || geom::dist_to_segment(q, r, s) <= TOL
                || geom::dist_to_segment(r, p, q) <= TOL
                || geom::dist_to_segment(s, p, q) <= TOL
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A circle about `c` of radius `r`, chorded `n` times, as a sketch line traces it.
    fn circle(c: P2, r: f64, n: usize) -> (Vec<P2>, Traced) {
        let ring: Vec<P2> = (0..n).map(|k| k as f64 * TAU / n as f64).map(|t| c + P2(t.cos(), t.sin()) * r).collect();
        let mut pts = ring.clone();
        pts.extend(ring.first().copied());
        let lo = c - P2(r + TOL, r + TOL);
        (ring, Traced { pts, circle: Some((c, r)), lo, hi: c + P2(r + TOL, r + TOL) })
    }

    /// A straight line from `a` to `b`, traced.
    fn line(a: P2, b: P2) -> Traced {
        let lo = P2(a.0.min(b.0) - TOL, a.1.min(b.1) - TOL);
        Traced { pts: vec![a, b], circle: None, lo, hi: P2(a.0.max(b.0) + TOL, a.1.max(b.1) + TOL) }
    }

    #[test]
    fn a_loop_round_a_whole_circle_and_on_past_it_has_no_exact_profile() {
        // Round the circle back to its first corner, out to a point and back: the circle's run ends where it starts.
        let (mut ring, round) = circle(P2(0.0, 0.0), 100.0, 16);
        let (start, out) = (ring[0], P2(300.0, 0.0));
        ring.extend([start, out]);
        let lines = [round, line(start, out)];
        assert_eq!(exact_loop(&ring, &lines), None);
        // The circle alone: two halves.
        let (ring, round) = circle(P2(0.0, 0.0), 100.0, 16);
        let halves = exact_loop(&ring, &[round]).unwrap();
        assert_eq!(halves.len(), 2);
        assert!(halves.iter().zip([1, 0]).all(|(e, next)| e.arc(halves[next].start).is_some()));
    }

    #[test]
    fn a_corner_off_its_line_or_circle_is_not_fitted_to_it() {
        let (mut ring, round) = circle(P2(5.0, 5.0), 100.0, 32);
        assert!(exact_loop(&ring, std::slice::from_ref(&round)).is_some());
        // Half a millimetre off the circle, within the chords' sag and the sketch's TOL: refused, not refitted.
        ring[7] = ring[7] + (ring[7] - P2(5.0, 5.0)).unit() * 0.5;
        assert_eq!(exact_loop(&ring, &[round]), None);
    }
}
