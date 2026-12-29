//! F6e: a Sweep's (or a Swept Blend's) path that needn't lie on one plane, `sweep.path` in place of the lines of its `sketch`.
//! It is a chain of legs ([`PathLeg`]): an edge of another of the family's forms, a reference line, or a line or an arc drawn
//! on a plane of its own. An edge is named by the two faces that meet there, by the keys paint names them by ([`FormFace`]), so
//! the path follows the form as its types flex it; an arc or a circle is one edge.
//!
//! How the profile stands is set once, by the first leg. On an edge, its +y points out of one of the two faces (`sweep.on_face`,
//! else the first named) and its +x out past the edge, and the way the path runs follows: with its x to the right of someone
//! looking along it, counter-clockwise about that face seen from outside. On a reference line +y is
//! the form's host plane's normal, and on a drawn leg that of the plane it is drawn on, as on a sketched path; a line along
//! that normal takes the plane's y. From there the profile is carried along, turned at each bend by the least turn that takes
//! one way to the next, and mitred on the plane that halves the bend. One profile mitred so can't lie against every face a path
//! that leaves its plane passes: up a rake it is rolled by the pitch, which [`Route::leans`] says. A sketched path is the same
//! on one plane ([`Route::flat`]).

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::faces::FormFace;
use super::forms::{self, FormKind, MAX_RING};
use super::sketch::{FormCurve, FormLine, MAX_SKETCH, RawFormLine, chorded};
use super::*;
use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::model::TOL;
use crate::view3d::{add, cross, dot, mul, sub};

/// The most forms built to work one path out, what a form followed itself follows counted again: past it, a path is refused.
const MAX_FOLLOWED: usize = 256;

/// The most a closed path may come back turned, as the sine of the turn: a rounding, not a twist.
const CLOSES: f64 = 1e-3;

/// A leg of a path: a part of the family, with an id and a GUID, and what it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawLeg", into = "RawLeg")]
pub struct PathLeg {
    pub id: Id,
    pub guid: Guid,
    pub along: Along,
}

/// What a leg runs along.
#[derive(Clone, Debug, PartialEq)]
pub enum Along {
    /// An edge of another form of the family.
    Edge(EdgeRef),
    /// A reference line of the family.
    Line(Guid),
    /// A line, an arc, a circle, an ellipse or a spline drawn on a plane of its own, in that plane's axes.
    Drawn { on: PlaneRef, curve: FormCurve },
}

/// The edge of form `form` where faces `between` meet, in either order. Where they meet in more than one place (an arc closed by
/// one line), the one the edge with face `after` comes before, going counter-clockwise round the first face seen from outside:
/// a key too, so it holds as the form is flexed and copied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeRef {
    pub form: Guid,
    pub between: [FormFace; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<FormFace>,
}

/// A leg as a file and a command give it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLeg {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    id: Id,
    #[serde(default, skip_serializing_if = "Guid::is_nil")]
    guid: Guid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edge: Option<EdgeRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    on: Option<PlaneRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    centre: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radius: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radii: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<[Expr; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    control: Option<Vec<[Expr; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    knots: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fit: Option<Vec<[Expr; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_tangent: Option<P2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end_tangent: Option<P2>,
}

impl RawLeg {
    /// The line it is drawn as, its fields a sketch line's.
    fn sketched(&mut self) -> RawFormLine {
        RawFormLine {
            start: self.start.take(),
            end: self.end.take(),
            turn: self.turn.take(),
            centre: self.centre.take(),
            radius: self.radius.take(),
            radii: self.radii.take(),
            angle: self.angle.take(),
            span: self.span.take(),
            control: self.control.take(),
            knots: self.knots.take(),
            fit: self.fit.take(),
            start_tangent: self.start_tangent.take(),
            end_tangent: self.end_tangent.take(),
            ..RawFormLine::default()
        }
    }
}

impl TryFrom<RawLeg> for PathLeg {
    type Error = String;
    fn try_from(mut r: RawLeg) -> Result<PathLeg, String> {
        let drawn = r.sketched();
        let along = match (r.edge, r.line, r.on) {
            (Some(edge), None, None) if drawn.is_empty() => Along::Edge(edge),
            (None, Some(line), None) if drawn.is_empty() => Along::Line(line),
            (None, None, Some(on)) => {
                Along::Drawn { on, curve: FormLine::try_from(drawn).map_err(|e| format!("a path's leg drawn `on` a plane: {e}"))?.curve }
            }
            _ => {
                return Err("a path's leg is an `edge` ({form, between: [face, face]}), a reference `line`, or drawn `on` a plane with \
                            a sketch line's fields: `start` and `end` (and a `turn` for an arc), `centre` and `radius`, an ellipse's \
                            or a spline's"
                    .into());
            }
        };
        Ok(PathLeg { id: r.id, guid: r.guid, along })
    }
}

impl From<PathLeg> for RawLeg {
    fn from(l: PathLeg) -> RawLeg {
        let mut r = RawLeg { id: l.id, guid: l.guid, ..RawLeg::default() };
        match l.along {
            Along::Edge(e) => r.edge = Some(e),
            Along::Line(g) => r.line = Some(g),
            Along::Drawn { on, curve } => {
                let c = RawFormLine::from(FormLine { id: 0, guid: Guid::default(), curve, axis: false });
                r = RawLeg {
                    on: Some(on),
                    start: c.start,
                    end: c.end,
                    turn: c.turn,
                    centre: c.centre,
                    radius: c.radius,
                    radii: c.radii,
                    angle: c.angle,
                    span: c.span,
                    control: c.control,
                    knots: c.knots,
                    fit: c.fit,
                    start_tangent: c.start_tangent,
                    end_tangent: c.end_tangent,
                    ..r
                };
            }
        }
        r
    }
}

impl crate::library::HasPart for PathLeg {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl PathLeg {
    /// A leg along `along`, with no id or GUID yet.
    pub fn new(along: Along) -> PathLeg {
        PathLeg { id: 0, guid: Guid::default(), along }
    }

    /// Its numbers, a drawn one's.
    pub fn exprs(&self) -> Vec<&Expr> {
        match &self.along {
            Along::Drawn { curve, .. } => curve.exprs(),
            _ => Vec::new(),
        }
    }

    /// [`PathLeg::exprs`], to change.
    pub fn exprs_mut(&mut self) -> Vec<&mut Expr> {
        match &mut self.along {
            Along::Drawn { curve, .. } => curve.exprs_mut(),
            _ => Vec::new(),
        }
    }

    /// The form it follows an edge of.
    pub fn follows(&self) -> Option<Guid> {
        match &self.along {
            Along::Edge(e) => Some(e.form),
            _ => None,
        }
    }

    /// The form, its faces or the reference line it follows given to `to`, as a copy names its own.
    pub(super) fn rename(&mut self, to: &dyn Fn(Guid) -> Guid) {
        match &mut self.along {
            Along::Edge(e) => {
                e.form = to(e.form);
                for f in e.between.iter_mut().chain(&mut e.after) {
                    *f = f.renamed(to);
                }
            }
            Along::Line(g) => *g = to(*g),
            Along::Drawn { .. } => {}
        }
    }
}

/// An edge of a built solid: the faces that meet along it, and its points, run with the first face on the left. A closed one's
/// first point isn't repeated.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub between: [FormFace; 2],
    /// The face round each of the two that comes before this edge, where one does ([`EdgeRef::after`]).
    pub after: [Option<FormFace>; 2],
    pub points: Vec<P3>,
    pub closed: bool,
    /// Each segment's two faces' normals there, out of the solid.
    pub out: Vec<[P3; 2]>,
}

impl Edge {
    /// The same edge the other way round: its faces and its way swapped.
    fn turned(mut self) -> Edge {
        self.between.swap(0, 1);
        self.after.swap(0, 1);
        self.points.reverse();
        self.out.reverse();
        // The segment that closes it is last again.
        if self.closed && !self.out.is_empty() {
            self.out.rotate_left(1);
        }
        self.out.iter_mut().for_each(|n| n.swap(0, 1));
        self
    }
}

/// A point to the micron, to match corners by.
fn key(p: &P3) -> [i64; 3] {
    p.map(|x| (x * 1e3).round() as i64)
}

fn length(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: P3) -> Option<P3> {
    let l = length(a);
    (l > 1e-12 && l.is_finite()).then(|| mul(a, 1.0 / l))
}

/// The edges of a built solid's `tris` where two of its named faces meet: `faces` each triangle's, by place in `keys`. An edge
/// of a face with no key ([`FormFace::All`]) can't be named, and is left out.
pub fn edges(tris: &[[P3; 3]], faces: &[u32], keys: &[FormFace]) -> Vec<Edge> {
    struct Side {
        face: u32,
        forward: bool,
        out: P3,
    }
    struct Shared {
        a: P3,
        b: P3,
        sides: Vec<Side>,
    }
    if faces.len() != tris.len() {
        return Vec::new();
    }
    let mut at: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    // In the order the solid was built, which its types share.
    let mut shared: Vec<Shared> = Vec::new();
    for (t, face) in tris.iter().zip(faces) {
        let Some(out) = unit(cross(sub(t[1], t[0]), sub(t[2], t[0]))) else { continue };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (ka, kb) = (key(&a), key(&b));
            if ka == kb {
                continue;
            }
            let forward = ka < kb;
            let id = if forward { (ka, kb) } else { (kb, ka) };
            let i = *at.entry(id).or_insert_with(|| {
                let (a, b) = if forward { (a, b) } else { (b, a) };
                shared.push(Shared { a, b, sides: Vec::new() });
                shared.len() - 1
            });
            shared[i].sides.push(Side { face: *face, forward, out });
        }
    }
    // The faces across the edges of a face (run with it on the left) that end at a point.
    let mut into: HashMap<(u32, [i64; 3]), Vec<u32>> = HashMap::new();
    for s in &shared {
        if let [x, y] = s.sides.as_slice()
            && x.face != y.face
        {
            for (one, other) in [(x, y), (y, x)] {
                into.entry((one.face, key(if one.forward { &s.b } else { &s.a }))).or_default().push(other.face);
            }
        }
    }
    let before = |face: u32, at: &P3| match into.get(&(face, key(at))).map(Vec::as_slice) {
        Some([one]) => keys.get(*one as usize).filter(|k| !matches!(k, FormFace::All)).cloned(),
        _ => None,
    };
    // Each pair of faces' segments, run with the lesser face's own triangles.
    type Segment = (P3, P3, [P3; 2]);
    let mut pairs: Vec<([u32; 2], [FormFace; 2], Vec<Segment>)> = Vec::new();
    let mut of: HashMap<(u32, u32), usize> = HashMap::new();
    for s in &shared {
        let [x, y] = s.sides.as_slice() else { continue };
        if x.face == y.face || x.forward == y.forward {
            continue;
        }
        let (Some(kx), Some(ky)) = (keys.get(x.face as usize), keys.get(y.face as usize)) else { continue };
        if matches!(kx, FormFace::All) || matches!(ky, FormFace::All) || kx == ky {
            continue;
        }
        let (x, y, kx, ky) = if kx < ky { (x, y, kx, ky) } else { (y, x, ky, kx) };
        let i = *of.entry((x.face, y.face)).or_insert_with(|| {
            pairs.push(([x.face, y.face], [kx.clone(), ky.clone()], Vec::new()));
            pairs.len() - 1
        });
        let (a, b) = if x.forward { (s.a, s.b) } else { (s.b, s.a) };
        pairs[i].2.push((a, b, [x.out, y.out]));
    }
    let mut out = Vec::new();
    for (of, between, segments) in pairs {
        let mut starts: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        let mut ended: HashMap<[i64; 3], usize> = HashMap::new();
        for (i, (a, b, _)) in segments.iter().enumerate() {
            starts.entry(key(a)).or_default().push(i);
            *ended.entry(key(b)).or_default() += 1;
        }
        let mut used = vec![false; segments.len()];
        // From each segment nothing runs into, then round what is left.
        let first: Vec<usize> = (0..segments.len()).filter(|i| !ended.contains_key(&key(&segments[*i].0))).collect();
        for i in first.into_iter().chain(0..segments.len()) {
            if used[i] {
                continue;
            }
            let mut e = Edge { between: between.clone(), after: [None, None], points: vec![segments[i].0], closed: false, out: Vec::new() };
            let mut k = i;
            loop {
                used[k] = true;
                e.out.push(segments[k].2);
                let end = segments[k].1;
                if key(&end) == key(&e.points[0]) {
                    e.closed = true;
                    break;
                }
                e.points.push(end);
                match starts.get(&key(&end)).and_then(|s| s.iter().find(|j| !used[**j])) {
                    Some(j) => k = *j,
                    None => break,
                }
            }
            if let (false, Some(first), Some(last)) = (e.closed, e.points.first(), e.points.last()) {
                e.after = [before(of[0], first), before(of[1], last)];
            }
            out.push(e);
        }
    }
    out
}

/// A path worked out: its points in turn (a closed one's first not repeated), each segment's leg, and the frame the profile
/// starts from: the segment the first leg's middle is on, that point, and the way its y goes there.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<P3>,
    pub closed: bool,
    /// The place in `sweep.path` (or the sketch) of the leg each segment is of.
    pub legs: Vec<usize>,
    /// The normals of the two faces that meet along each segment, where it is an edge's.
    pub faces: Vec<Option<[P3; 2]>>,
    /// The first leg's middle.
    pub at: P3,
    /// The segment `at` is on.
    pub seed: usize,
    /// The profile's y there, square to that segment.
    pub up: P3,
    /// The way an open sketched path runs at its two ends, where that is its line's own: an arc's tangent, not its first
    /// chord's way. The profile stands square to it there, true to size, so it meets what it joins flush. None, by the chords.
    pub ends: Option<[P3; 2]>,
}

/// A leg's points in turn, whether they close, and the way the profile's y wants to go at each segment.
struct Piece3 {
    points: Vec<P3>,
    closed: bool,
    up: Vec<P3>,
    faces: Vec<Option<[P3; 2]>>,
}

impl Route {
    /// A sketched path's, on `host`: the profile's y its normal all along.
    pub(super) fn flat(path: &forms::Path, host: &Frame) -> Route {
        Route {
            points: path.points.iter().map(|p| host.point(*p, 0.0)).collect(),
            closed: path.closed,
            legs: path.lines.clone(),
            faces: vec![None; path.lines.len()],
            at: host.point(path.at, 0.0),
            seed: 0,
            up: host.z,
            ends: path.ends.map(|e| e.map(|d| host.dir(d))),
        }
    }

    /// The profile's axes, x then y, where leg `leg` starts; none for a leg it hasn't.
    pub fn stands_on(&self, leg: usize) -> Option<[P3; 2]> {
        let i = self.legs.iter().position(|l| *l == leg)?;
        let ways = self.ways();
        let (way, y) = (*ways.get(i)?, *self.ups(&ways).ok()?.get(i)?);
        Some([cross(way, y), y])
    }

    /// The legs that run along an edge the profile no longer stands on either face of, the path having left its plane: each
    /// by its place, with the least angle, in degrees, its y makes with the normal of one of them.
    pub fn leans(&self) -> Vec<(usize, f64)> {
        let Ok(ups) = self.ups(&self.ways()) else { return Vec::new() };
        let mut out: Vec<(usize, f64)> = Vec::new();
        for ((leg, faces), up) in self.legs.iter().zip(&self.faces).zip(ups) {
            let Some(faces) = faces else { continue };
            let angle = |n: &P3| length(cross(*n, up)).atan2(dot(*n, up)).to_degrees();
            let lean = angle(&faces[0]).min(angle(&faces[1]));
            if lean >= 0.5 && !out.iter().any(|(l, _)| l == leg) {
                out.push((*leg, lean));
            }
        }
        out
    }

    /// Whether standing the profile on the other face of the edge the first leg follows leaves no leg leaning, where one does.
    pub fn other_face_lies_flat(&self) -> bool {
        let ways = self.ways();
        let (Some(Some(faces)), Some(way)) = (self.faces.get(self.seed), ways.get(self.seed)) else { return false };
        if self.leans().is_empty() {
            return false;
        }
        let other = if dot(faces[0], self.up) >= dot(faces[1], self.up) { faces[1] } else { faces[0] };
        let Some(up) = unit(sub(other, mul(*way, dot(other, *way)))) else { return false };
        let turned = Route { up, ..self.clone() };
        turned.ups(&ways).is_ok() && turned.leans().is_empty()
    }

    fn ways(&self) -> Vec<P3> {
        let n = self.points.len();
        let segs = if self.closed { n } else { n.saturating_sub(1) };
        (0..segs).map(|i| unit(sub(self.points[(i + 1) % n], self.points[i])).unwrap_or([1.0, 0.0, 0.0])).collect()
    }

    /// The profile's y at each segment, carried from the seed by the least turn at each bend; refused where the path turns back
    /// on itself, or closes with the profile turned.
    fn ups(&self, ways: &[P3]) -> Result<Vec<P3>, String> {
        let n = ways.len();
        let mut ups = vec![self.up; n];
        for i in self.seed + 1..n {
            ups[i] = carried(ways[i - 1], ways[i], ups[i - 1]);
        }
        for i in (0..self.seed.min(n)).rev() {
            ups[i] = carried(ways[i + 1], ways[i], ups[i + 1]);
        }
        if self.closed && n > 1 {
            let back = carried(ways[n - 1], ways[0], ups[n - 1]);
            let (cos, sin) = (dot(back, ups[0]), length(cross(back, ups[0])));
            if sin > CLOSES || cos < 0.0 {
                return Err(format!(
                    "its path closes at {} with the profile turned {:.1}\u{b0} from how it started, since it doesn't lie on one plane: leave out an edge there, so its ends are free",
                    place(self.points[0]),
                    sin.atan2(cos).to_degrees()
                ));
            }
        }
        Ok(ups)
    }

    /// Where each point of the path puts the profile.
    pub(crate) fn stations(&self) -> Result<Vec<forms::Station>, String> {
        let (p, ways) = (&self.points, self.ways());
        let (n, segs) = (p.len(), ways.len());
        if segs == 0 {
            return Err("its path has no length".into());
        }
        let ups = self.ups(&ways)?;
        (0..n)
            .map(|k| {
                let before = if self.closed { (k + segs - 1) % segs } else { k.saturating_sub(1) };
                let after = if self.closed { k } else { k.min(segs - 1) };
                if let Some([first, last]) = self.ends
                    && (k == 0 || k == n - 1)
                {
                    let y = ups[before];
                    return Ok(forms::Station { at: p[k], x: cross(if k == 0 { first } else { last }, y), y });
                }
                let (d, half) = (ways[before], unit(add(ways[before], ways[after])));
                let c = half.map_or(0.0, |m| dot(d, m));
                let (Some(m), true) = (half, c >= 0.05) else {
                    return Err(format!("its path turns back on itself at {}: the profile can't follow it", place(p[k])));
                };
                // The profile's axes before the bend, taken along the path onto the plane that halves it.
                let y = ups[before];
                let onto = |v: P3| sub(v, mul(d, dot(v, m) / c));
                Ok(forms::Station { at: p[k], x: onto(cross(d, y)), y: onto(y) })
            })
            .collect()
    }

    /// The planes the profiles are drawn on: a Sweep's one, at its first leg's middle; a Swept Blend's two, at its ends.
    pub fn frames(&self, kind: FormKind) -> Vec<Frame> {
        let ways = self.ways();
        let Ok(ups) = self.ups(&ways) else { return Vec::new() };
        let frame = |at: P3, i: usize| {
            let (Some(way), Some(y)) = (ways.get(i), ups.get(i)) else { return None };
            Some(Frame { origin: at, x: cross(*way, *y), y: *y, z: mul(*way, -1.0) })
        };
        match kind {
            FormKind::Sweep => frame(self.at, self.seed).into_iter().collect(),
            FormKind::SweptBlend => {
                let ends = [self.points.first().map(|p| (*p, 0)), self.points.last().map(|p| (*p, ways.len().saturating_sub(1)))];
                ends.into_iter().flatten().filter_map(|(p, i)| frame(p, i)).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// `y`, square to way `a`, after the least turn that takes `a` to `b`.
fn carried(a: P3, b: P3, y: P3) -> P3 {
    // The turn is a mirror in the plane that halves the bend after one square to `a`, which `y` lies in.
    if dot(y, b).abs() <= 1e-12 {
        // Square to both ways, as on one plane: it stays.
        return y;
    }
    match unit(add(a, b)) {
        Some(m) => {
            let r = sub(y, mul(m, 2.0 * dot(y, m)));
            // Squared to `b` again, so a long path's roundings don't add up.
            let r = sub(r, mul(b, dot(r, b)));
            unit(r).unwrap_or(y)
        }
        None => y,
    }
}

/// A point, as an error names it.
fn place(p: P3) -> String {
    format!("({:.0}, {:.0}, {:.0})", p[0], p[1], p[2])
}

/// `pieces` (each leg's points) chained end to end into one path.
fn chained(pieces: Vec<Piece3>) -> Result<Route, String> {
    for (k, p) in pieces.iter().enumerate() {
        let len: f64 = p.points.windows(2).map(|w| length(sub(w[1], w[0]))).sum();
        if p.points.len() < 2 || len <= TOL || p.up.len() != p.points.len() - usize::from(!p.closed) {
            return Err(format!("its path's leg {} has no length", k + 1));
        }
    }
    let (points, closed, legs, ups, faces) = match pieces.as_slice() {
        [] => return Err("its path has no legs: pick edges for it, or draw it".into()),
        [one] => (one.points.clone(), one.closed, vec![0; one.up.len()], one.up.clone(), one.faces.clone()),
        many => {
            if let Some(k) = many.iter().position(|p| p.closed) {
                return Err(format!("its path's leg {} closes on itself: a path is that leg alone, or one chain without it", k + 1));
            }
            let mut verts: Vec<P3> = Vec::new();
            let mut vertex = |p: P3| match verts.iter().position(|v| length(sub(*v, p)) <= TOL) {
                Some(i) => i,
                None => {
                    verts.push(p);
                    verts.len() - 1
                }
            };
            let ends: Vec<(usize, usize)> = many.iter().map(|p| (vertex(p.points[0]), vertex(p.points[p.points.len() - 1]))).collect();
            let (order, closed) = forms::walk(&ends, verts.len(), &|v| place(verts[v]))?;
            let (mut points, mut legs, mut ups, mut faces): (Vec<P3>, _, Vec<P3>, _) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for (k, forward) in order {
                let mut p = many[k].points.clone();
                let (mut up, mut on) = (many[k].up.clone(), many[k].faces.clone());
                if !forward {
                    p.reverse();
                    up.reverse();
                    on.reverse();
                }
                legs.extend(std::iter::repeat_n(k, up.len()));
                ups.extend(up);
                faces.extend(on);
                points.extend(p.into_iter().skip(usize::from(!points.is_empty())));
                if points.len() > MAX_RING {
                    return Err(format!("its path has more than {MAX_RING} points"));
                }
            }
            if closed {
                points.pop();
            }
            (points, closed, legs, ups, faces)
        }
    };
    let n = points.len();
    if n > MAX_RING {
        return Err(format!("its path has more than {MAX_RING} points"));
    }
    // The first leg's middle, and the segment it is on.
    let span = |i: usize| length(sub(points[(i + 1) % n], points[i]));
    let mine: Vec<usize> = (0..legs.len()).filter(|i| legs[*i] == 0).collect();
    let mut left = mine.iter().map(|i| span(*i)).sum::<f64>() / 2.0;
    let mut seed = mine.first().copied().unwrap_or(0);
    let mut at = points[seed];
    // A closed leg is a ring with no middle of its own: its first side's.
    if closed && pieces.len() == 1 {
        at = mul(add(points[0], points[1 % n]), 0.5);
    } else {
        for i in mine {
            let len = span(i);
            seed = i;
            if left <= len {
                at = add(points[i], mul(sub(points[(i + 1) % n], points[i]), if len > 0.0 { left / len } else { 0.0 }));
                break;
            }
            left -= len;
        }
    }
    let route = Route { points, closed, legs, faces, at, seed, up: [0.0; 3], ends: None };
    let way = route.ways().get(seed).copied().ok_or("its path has no length")?;
    let up = ups.get(seed).copied().unwrap_or([0.0, 0.0, 1.0]);
    let up = unit(sub(up, mul(way, dot(up, way)))).ok_or("its profile can't stand on its first leg: put another leg first")?;
    checked(Route { up, ..route })
}

/// The path through `lines`, end to end, the profile's y up where it may be.
#[cfg(test)]
pub(crate) fn through(lines: &[[P3; 2]]) -> Result<Route, String> {
    let piece = |l: &[P3; 2]| Piece3 { points: l.to_vec(), closed: false, up: vec![[0.0, 0.0, 1.0]], faces: vec![None] };
    chained(lines.iter().map(piece).collect())
}

/// `route` refused where two of its segments not next to each other cross or touch.
fn checked(route: Route) -> Result<Route, String> {
    let p = &route.points;
    let n = p.len();
    let segs = route.legs.len();
    let boxed: Vec<[P3; 2]> = (0..segs)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            [std::array::from_fn(|k| a[k].min(b[k]) - 1e-3), std::array::from_fn(|k| a[k].max(b[k]) + 1e-3)]
        })
        .collect();
    for i in 0..segs {
        if length(sub(p[(i + 1) % n], p[i])) <= 1e-9 {
            return Err("its path has a segment of no length".into());
        }
        for j in i + 2..segs {
            if (route.closed && i == 0 && j == segs - 1)
                || (0..3).any(|k| boxed[i][1][k] < boxed[j][0][k] || boxed[j][1][k] < boxed[i][0][k])
            {
                continue;
            }
            if apart(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) < 1e-3 {
                return Err(format!("its path crosses itself near {}", place(p[i])));
            }
        }
    }
    Ok(route)
}

/// How near segments `ab` and `cd` come.
fn apart(a: P3, b: P3, c: P3, d: P3) -> f64 {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let den = uu * vv - uv * uv;
    let on = |x: f64, y: f64| if y > 0.0 { (x / y).clamp(0.0, 1.0) } else { 0.0 };
    // The nearest of the lines, held to the first segment; then the second's nearest to that, held; then the first's again.
    let s = if den > 1e-12 * uu * vv { ((uv * vw - vv * uw) / den).clamp(0.0, 1.0) } else { 0.0 };
    let t = on(uv * s + vw, vv);
    let s = on(uv * t - uw, uu);
    length(sub(add(a, mul(u, s)), add(c, mul(v, t))))
}

impl Form {
    /// The legs of its path, where it has one of its own rather than a sketch's.
    pub fn legs(&self) -> &[PathLeg] {
        self.sweep.as_ref().map_or(&[], |s| s.path.as_slice())
    }

    /// The planes it is drawn on: its host, and each drawn leg's own.
    pub(super) fn hosts_mut(&mut self, f: &mut dyn FnMut(&mut PlaneRef)) {
        f(&mut self.host);
        for l in self.sweep.iter_mut().flat_map(|s| &mut s.path) {
            if let Along::Drawn { on, .. } = &mut l.along {
                f(on);
            }
        }
    }

    /// The planes it is drawn on ([`Form::hosts_mut`]).
    pub(super) fn hosts(&self) -> impl Iterator<Item = PlaneRef> + '_ {
        let legs = self.legs().iter().filter_map(|l| match &l.along {
            Along::Drawn { on, .. } => Some(*on),
            _ => None,
        });
        std::iter::once(self.host).chain(legs)
    }

    /// The forms and the reference lines its path follows.
    pub fn follows(&self) -> impl Iterator<Item = Guid> + '_ {
        self.legs().iter().filter_map(|l| match &l.along {
            Along::Edge(e) => Some(e.form),
            Along::Line(g) => Some(*g),
            Along::Drawn { .. } => None,
        })
    }

    /// Whether its path is legs rather than its sketch's lines.
    pub fn routed(&self) -> bool {
        !self.legs().is_empty()
    }

    /// Whether its path runs along the reference line `guid`, or on a plane it is.
    pub(super) fn names(&self, guid: Guid) -> bool {
        self.legs().iter().any(|l| match &l.along {
            Along::Edge(_) => false,
            Along::Line(g) => *g == guid,
            Along::Drawn { on, .. } => on.guid() == guid,
        })
    }

    /// The forms its path follows edges of, each once.
    pub fn followed(&self) -> BTreeSet<Guid> {
        self.legs().iter().filter_map(PathLeg::follows).collect()
    }
}

impl Family {
    /// Every leg of its sweeps' paths, to change: parts of the library.
    pub(crate) fn path_legs_mut(&mut self) -> impl Iterator<Item = &mut PathLeg> {
        self.forms.iter_mut().filter_map(|f| f.sweep.as_mut()).flat_map(|s| &mut s.path)
    }

    /// How many forms are built to work form `i`'s path out, what those follow counted too: refused where it comes back to a form
    /// on the way, or to too many.
    fn followed_by(&self, i: usize, on: &mut Vec<usize>, known: &mut HashMap<usize, usize>) -> Result<usize, String> {
        if let Some(n) = known.get(&i) {
            return Ok(*n);
        }
        if on.contains(&i) {
            return Err(format!("its path follows form {}, whose own path follows it back", i + 1));
        }
        on.push(i);
        let mut n = 0usize;
        for g in self.forms.get(i).map(Form::followed).unwrap_or_default() {
            if let Some(j) = self.forms.iter().position(|f| f.guid == g && !g.is_nil()) {
                n = n.saturating_add(1).saturating_add(self.followed_by(j, on, known)?);
            }
            if n > MAX_FOLLOWED {
                return Err(format!(
                    "its path takes more than {MAX_FOLLOWED} forms to work out, those followed by the ones it follows among them"
                ));
            }
        }
        on.pop();
        known.insert(i, n);
        Ok(n)
    }

    /// Why the paths of its forms can't be, if they can't: a leg along a form or a line it hasn't, or whose edges have no names, or
    /// a form that follows itself.
    pub(super) fn check_routes(&self) -> Result<(), String> {
        let mut known = HashMap::new();
        let mut total = 0usize;
        for (i, form) in self.forms.iter().enumerate().filter(|(_, f)| f.routed()) {
            let who = format!("form {}", i + 1);
            if form.legs().len() > MAX_SKETCH {
                return Err(format!("{who}: its path has {} legs, more than {MAX_SKETCH}", form.legs().len()));
            }
            for (k, leg) in form.legs().iter().enumerate() {
                self.leg_ok(form, leg).map_err(|e| format!("{who}: its path's leg {}: {e}", k + 1))?;
            }
            if let Some(on) = form.sweep.as_ref().and_then(|s| s.on_face.as_ref()) {
                let first = form.legs().first().map(|l| &l.along);
                if !matches!(first, Some(Along::Edge(e)) if e.between.contains(on)) {
                    return Err(format!("{who}: `sweep.on_face` is one of the two faces of the edge its path's first leg follows"));
                }
            }
            total = total.saturating_add(self.followed_by(i, &mut Vec::new(), &mut known).map_err(|e| format!("{who}: {e}"))?);
            if total > MAX_FOLLOWED {
                return Err(format!("its sweeps' paths take more than {MAX_FOLLOWED} forms to work out: follow fewer sweeps with sweeps"));
            }
        }
        Ok(())
    }

    fn leg_ok(&self, form: &Form, leg: &PathLeg) -> Result<(), String> {
        match &leg.along {
            Along::Edge(e) => {
                let i =
                    self.forms.iter().position(|f| f.guid == e.form && !e.form.is_nil()).ok_or_else(|| {
                        format!("it follows an edge of form {}, which isn't one of the family's: pick another edge", e.form)
                    })?;
                let of = &self.forms[i];
                if of.guid == form.guid {
                    return Err("it follows an edge of its own form".into());
                }
                if !of.mesh.is_empty() || !of.code.is_empty() {
                    let what = if of.code.is_empty() { "a mesh" } else { "Model by Code" };
                    return Err(format!("form {} is {what}, whose edges have no names to follow", i + 1));
                }
                if e.between[0] == e.between[1] {
                    return Err("`between` names two faces that meet, not one twice".into());
                }
                for f in &e.between {
                    if matches!(f, FormFace::Edge(_)) {
                        return Err(format!("form {}'s lines have no GUIDs to name its edges by: save the family first", i + 1));
                    }
                    if matches!(f, FormFace::All | FormFace::Cut { .. }) {
                        return Err(
                            "it follows the edge of a face a cut made, or one with no name: only a form's own edges can be followed".into(),
                        );
                    }
                    if !of.has_original_face(f) {
                        return Err(format!("form {} has no face {}", i + 1, serde_json::to_string(f).unwrap_or_default()));
                    }
                }
                Ok(())
            }
            Along::Line(g) => match self.lines.iter().any(|l| l.guid == *g && !g.is_nil()) {
                true => Ok(()),
                false => Err(format!("reference line {g} isn't one of the family's")),
            },
            Along::Drawn { on, .. } => self.frame(on).map(|_| ()).map_err(|e| format!("its plane: {e}")),
        }
    }

    /// The path form `form`'s legs make, sized by `values`. A form it follows needn't be shown: a guide whose `visible` is off
    /// carries it all the same.
    pub(super) fn route<'a>(
        &'a self,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Result<Route, String> {
        let host = self.frame(&form.host).map_err(|e| format!("its host: {e}"))?;
        // Sound before anything is built: a family still being edited may not have been checked.
        if let Some(i) = self.forms.iter().position(|f| std::ptr::eq(f, form)) {
            self.followed_by(i, &mut Vec::new(), &mut HashMap::new())?;
        }
        let legs = form.legs();
        if legs.len() > MAX_SKETCH {
            return Err(format!("its path has {} legs, more than {MAX_SKETCH}", legs.len()));
        }
        // Each form followed built once, before anything cuts it.
        let mut built: HashMap<Guid, Vec<Edge>> = HashMap::new();
        let mut pieces = Vec::with_capacity(legs.len());
        for (k, leg) in legs.iter().enumerate() {
            let who = |e: String| format!("its path's leg {}: {e}", k + 1);
            self.leg_ok(form, leg).map_err(who)?;
            pieces.push(match &leg.along {
                Along::Edge(e) => {
                    if let std::collections::hash_map::Entry::Vacant(slot) = built.entry(e.form) {
                        let i = self.forms.iter().position(|f| f.guid == e.form).unwrap_or(usize::MAX);
                        let of = self.forms.get(i).ok_or_else(|| who("its form is gone".into()))?;
                        let shape = self.shape(of, values, read).map_err(|e| who(format!("form {}: {e}", i.saturating_add(1))))?;
                        slot.insert(shape.iter().flat_map(|p| edges(&p.tris, &p.faces, &p.keys)).collect());
                    }
                    let edge = edge_of(built.get(&e.form).map_or(&[], Vec::as_slice), e).map_err(who)?;
                    // The first leg's says how the profile stands: on the face asked for, on its left.
                    let on = form.sweep.as_ref().and_then(|s| s.on_face.as_ref()).filter(|on| k == 0 && edge.between[1] == **on);
                    let edge = if on.is_some() { edge.turned() } else { edge };
                    Piece3 {
                        up: edge.out.iter().map(|n| n[0]).collect(),
                        faces: edge.out.iter().copied().map(Some).collect(),
                        points: edge.points,
                        closed: edge.closed,
                    }
                }
                Along::Line(g) => {
                    let l = self.lines.iter().find(|l| l.guid == *g).ok_or_else(|| who("its reference line is gone".into()))?;
                    Piece3 { points: vec![l.start, l.end], closed: false, up: vec![upright(&host, sub(l.end, l.start))], faces: vec![None] }
                }
                Along::Drawn { on, curve } => {
                    let plane = self.frame(on).map_err(who)?;
                    let line = curve.drawn(&mut |e| number(e, values, read)).map_err(who)?;
                    let line = chorded(&crate::sketch::SketchLine::from(line)).curve;
                    let closed = line.is_closed();
                    let mut points: Vec<P2> = line.points();
                    if closed && points.len() > 1 && points[0].dist(points[points.len() - 1]) <= 1e-9 {
                        points.pop();
                    }
                    let up = vec![plane.z; points.len().saturating_sub(usize::from(!closed))];
                    Piece3 { points: points.into_iter().map(|p| plane.point(p, 0.0)).collect(), closed, faces: vec![None; up.len()], up }
                }
            });
        }
        chained(pieces)
    }

    /// The planes form `form`'s profiles are drawn on, whichever way its path is given ([`forms::profile_frames`]).
    pub(super) fn profile_planes<'a>(
        &'a self,
        form: &'a Form,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<Node, String>>,
    ) -> Vec<Frame> {
        if form.routed() {
            return self.route(form, values, read).map_or_else(|_| Vec::new(), |r| r.frames(form.kind()));
        }
        match self.frame(&form.host) {
            Ok(host) => forms::profile_frames(form, &host, &mut |e| number(e, values, read)),
            Err(_) => Vec::new(),
        }
    }

    /// The path form `i`'s legs make for `values`, where it has them ([`Form::routed`]).
    pub fn followed_path(&self, i: usize, values: &BTreeMap<String, Val>) -> Result<Route, String> {
        let flexed = self.flexed(values).map_err(|e| e.to_string())?;
        let form = flexed.forms.get(i).filter(|f| f.routed()).ok_or("it has no path of its own legs")?;
        flexed.route(form, values, &mut HashMap::new())
    }

    /// The edges of its forms a path may follow, each as it would be named, sized by `values`, but form `skip`'s and those that
    /// follow it: what Pick 3D Edges picks. Each stands the profile on the face that faces `up` the more.
    pub fn followable(&self, values: &BTreeMap<String, Val>, skip: Option<usize>, up: P3) -> Vec<(EdgeRef, Edge)> {
        let Ok(f) = self.flexed(values) else { return Vec::new() };
        let mut read = HashMap::new();
        let mut out = Vec::new();
        for (i, form) in f.forms.iter().enumerate() {
            if Some(i) == skip || form.guid.is_nil() || !form.sketched() || f.comes_back(i, skip) {
                continue;
            }
            // One that isn't shown can't be picked.
            let Ok(Some(solid)) = f.solid(i, values, &mut read) else { continue };
            let found = edges(&solid.tris, &solid.faces, &solid.keys);
            // Those a leg may name ([`Family::leg_ok`]).
            let named = |e: &Edge| {
                let own =
                    |f: &FormFace| !matches!(f, FormFace::Edge(_) | FormFace::All | FormFace::Cut { .. }) && form.has_original_face(f);
                e.between[0] != e.between[1] && e.between.iter().all(own)
            };
            for e in found.iter().filter(|e| named(e)) {
                let faces: [f64; 2] = std::array::from_fn(|k| e.out.iter().map(|n| dot(n[k], up)).sum());
                let e = if faces[1] > faces[0] + 1e-9 * e.out.len() as f64 { e.clone().turned() } else { e.clone() };
                let mut r = EdgeRef { form: form.guid, between: e.between.clone(), after: None };
                if edge_of(&found, &r).is_err() {
                    r.after = e.after[0].clone();
                    // Two edges no key tells apart can't be named.
                    if r.after.is_none() || edge_of(&found, &r).is_err() {
                        continue;
                    }
                }
                out.push((r, e));
                if out.len() >= sketch::MAX_EDGES {
                    return out;
                }
            }
        }
        out
    }

    /// Whether form `i`'s path comes, through what it follows, to form `to`.
    fn comes_back(&self, i: usize, to: Option<usize>) -> bool {
        let Some(to) = to else { return false };
        let (mut seen, mut next) = (BTreeSet::from([i]), vec![i]);
        while let Some(k) = next.pop() {
            if k == to {
                return true;
            }
            for g in self.forms.get(k).map(Form::followed).unwrap_or_default() {
                if let Some(j) = self.forms.iter().position(|f| f.guid == g)
                    && seen.insert(j)
                {
                    next.push(j);
                }
            }
        }
        false
    }
}

/// The edge `e` names among those of its form's solid, run with its first face on the left; or why there is none.
fn edge_of(among: &[Edge], e: &EdgeRef) -> Result<Edge, String> {
    let [a, b] = &e.between;
    let mut found = among.iter().filter_map(|x| match &x.between {
        [p, q] if p == a && q == b => Some((x, false)),
        [p, q] if p == b && q == a => Some((x, true)),
        _ => None,
    });
    let after = |(x, turned): &(&Edge, bool)| e.after.is_none() || x.after[usize::from(*turned)] == e.after;
    let mut mine = found.by_ref().filter(after);
    match (mine.next(), mine.next()) {
        (Some((x, turned)), None) => Ok(if turned { x.clone().turned() } else { x.clone() }),
        (Some(_), Some(_)) => Err("its two faces meet in more than one place: say which with `after`, the face that comes before \
                                   the edge going counter-clockwise round the first"
            .into()),
        (None, _) => Err("the two faces it runs between don't meet at this size: pick another edge".into()),
    }
}

/// The way a profile's y goes on a line running along `d`, on `host`: its normal, or its y where the line runs along that.
fn upright(host: &Frame, d: P3) -> P3 {
    match unit(d) {
        Some(d) if dot(d, host.z).abs() > 1.0 - 1e-6 => host.y,
        _ => host.z,
    }
}

/// `legs` with every edge of the loop of its first face that `edge` is on, end to end from it: what Tab takes at a pick.
pub fn loop_of(among: &[(EdgeRef, Edge)], edge: &EdgeRef) -> Vec<EdgeRef> {
    let face = &edge.between[0];
    // Every edge of that face, named with it first.
    let mine: Vec<(EdgeRef, Edge)> = among
        .iter()
        .filter(|(r, _)| r.form == edge.form && r.between.contains(face))
        .map(|(r, e)| if r.between[0] == *face { (r.clone(), e.clone()) } else { turned_ref(r, e) })
        .collect();
    let Some(start) = mine.iter().position(|(r, _)| r == edge) else { return vec![edge.clone()] };
    if mine[start].1.closed {
        return vec![edge.clone()];
    }
    let mut out = vec![edge.clone()];
    let mut used = vec![false; mine.len()];
    used[start] = true;
    let first = mine[start].1.points.first().map(key);
    let mut end = mine[start].1.points.last().map(key);
    while end != first {
        let next = (0..mine.len()).find(|i| !used[*i] && !mine[*i].1.closed && mine[*i].1.points.first().map(key) == end);
        let Some(i) = next else { break };
        used[i] = true;
        out.push(mine[i].0.clone());
        end = mine[i].1.points.last().map(key);
    }
    out
}

/// The same edge named with its faces the other way round: the profile stood on the other face, the path run the other way.
pub fn turned_ref(r: &EdgeRef, e: &Edge) -> (EdgeRef, Edge) {
    let [a, b] = r.between.clone();
    let after = r.after.as_ref().and_then(|_| e.after[1].clone());
    (EdgeRef { form: r.form, between: [b, a], after }, e.clone().turned())
}
