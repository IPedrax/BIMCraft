//! Paths and curbs: a path is a sub-division of a toposolid drawn as a centreline with a width, its top the ground's
//! tilted across by a cross slope or crowned, and a curb is a kerb swept along a path's edge
//! ([the site](../../../../docs/areas/site.md#paths-and-curbs)). The path's outline is worked out from its centreline
//! by the commands that set it, never by the model's check; its top and its curbs are worked out when asked.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{absent, bad, element_id, flag, hundredth, m2, num, only, points, string};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, Model, TOL, Toposolid};
use crate::site::topo;
use crate::walls::Plane;

/// The widest a path is, and the steepest it falls across, percent.
pub const MAX_WIDTH: f64 = 100_000.0;
pub const MAX_CROSS_SLOPE: f64 = 20.0;
/// The most corners a centreline has, and the most ramps a curb has.
pub const MAX_CENTRELINE: usize = 500;
pub const MAX_RAMPS: usize = 50;
/// The largest a curb is, either way, mm.
pub const MAX_CURB: f64 = 2000.0;

/// A path's own: the line it runs along, how wide it is, and how its top falls across.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSpec {
    pub centreline: Vec<P2>,
    pub width: f64,
    /// How its top falls across, percent: to the right of the way the centreline runs when over 0, to the left when
    /// under; with `crown`, both ways from the centreline by this much.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cross_slope: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crown: bool,
    #[serde(default, skip_serializing_if = "Curbs::is_none")]
    pub curbs: Curbs,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// A path's curbs: along its left edge and its right, as its centreline runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curbs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Curb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Curb>,
}

impl Curbs {
    pub fn is_none(&self) -> bool {
        self.left.is_none() && self.right.is_none()
    }
}

/// A kerb's section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurbProfile {
    /// Upright faces.
    #[default]
    Square,
    /// Its face to the path leans back from the path's top to the curb's.
    Splayed,
    /// Upright for the lower half of what shows, leaning back over the upper.
    HalfBattered,
}

/// A curb: a kerb `width` wide and `height` deep, its top `reveal` over the path's edge, standing against that edge on
/// the ground beside the path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curb {
    pub height: f64,
    pub width: f64,
    /// How far its top stands over the path's top at the edge, mm.
    pub reveal: f64,
    #[serde(default)]
    pub profile: CurbProfile,
    /// The material it is shown in, one of the project's by name; none, concrete's grey.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Dropped kerbs: where along the edge (mm from its start) and how wide the curb lies flush with the path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ramps: Vec<CurbRamp>,
}

impl Curb {
    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let Curb { height: _, width: _, reveal: _, profile: _, material, ramps: _ } = self;
        crate::names::material(material, crate::names::Slot::by_name("curb"), f);
    }
}

impl Default for Curb {
    fn default() -> Curb {
        Curb { height: 300.0, width: 150.0, reveal: 150.0, profile: CurbProfile::Square, material: String::new(), ramps: Vec::new() }
    }
}

/// A dropped kerb: its middle `at` mm along the curb's edge, flush with the path over `width` mm, rising either side at
/// the slope the project's building code allows a ramp.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurbRamp {
    pub at: f64,
    pub width: f64,
}

/// A curb along some edges of a sub-division's outline: from corner `from` round to corner `to` (counted from 0; the
/// same, all the way round).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeCurb {
    pub from: usize,
    pub to: usize,
    #[serde(flatten)]
    pub curb: Curb,
}

/// A line offset `d` mm to its left (to its right when under 0), its corners mitred. None where it turns back on itself
/// too sharply to mitre.
pub fn offset(line: &[P2], d: f64) -> Option<Vec<P2>> {
    let normal = |a: P2, b: P2| {
        let v = b - a;
        let len = v.length();
        (len > TOL).then_some(P2(-v.1 / len, v.0 / len))
    };
    let n = line.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let here = *line.get(i)?;
        let before = if i > 0 { normal(*line.get(i - 1)?, here) } else { None };
        let after = if i + 1 < n { normal(here, *line.get(i + 1)?) } else { None };
        let at = match (before, after) {
            (Some(a), Some(b)) => {
                let k = 1.0 + a.dot(b);
                // Past about 150° the mitre runs away.
                if k < 0.07 {
                    return None;
                }
                here + (a + b) * (d / k)
            }
            (Some(a), None) | (None, Some(a)) => here + a * d,
            (None, None) => return None,
        };
        out.push(at);
    }
    Some(out)
}

/// The outline of a path `width` wide along `line`: its right edge out and its left edge back, counter-clockwise.
pub fn outline(line: &[P2], width: f64) -> Option<Vec<P2>> {
    let (left, right) = (offset(line, width / 2.0)?, offset(line, -width / 2.0)?);
    Some(right.into_iter().chain(left.into_iter().rev()).collect())
}

/// Where `ring` crosses itself, if it does.
pub fn crossing(ring: &[P2]) -> Option<P2> {
    let edges: Vec<(P2, P2)> = geom::ring_edges(ring).collect();
    let n = edges.len();
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let ((a, b), (c, d)) = (edges[i], edges[j]);
            let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
            if (side(a, b, c) > 0.0) != (side(a, b, d) > 0.0)
                && (side(c, d, a) > 0.0) != (side(c, d, b) > 0.0)
                && let Some(x) = geom::line_intersection(a, b, c, d)
            {
                return Some(x);
            }
        }
    }
    None
}

/// A stretch of a path beside one stretch of its centreline: the quadrilateral from the centreline out to one edge, the
/// centreline's start there, its left normal, and which side this is (1 left, -1 right).
struct Strip {
    ring: Vec<P2>,
    a: P2,
    normal: P2,
    side: f64,
}

fn strips(spec: &PathSpec) -> Vec<Strip> {
    let line = &spec.centreline;
    let (Some(left), Some(right)) = (offset(line, spec.width / 2.0), offset(line, -spec.width / 2.0)) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..line.len().saturating_sub(1) {
        let (Some(&a), Some(&b)) = (line.get(i), line.get(i + 1)) else { continue };
        let (Some(&l0), Some(&l1), Some(&r0), Some(&r1)) = (left.get(i), left.get(i + 1), right.get(i), right.get(i + 1)) else { continue };
        let v = b - a;
        let len = v.length();
        if len <= TOL {
            continue;
        }
        let normal = P2(-v.1 / len, v.0 / len);
        out.push(Strip { ring: vec![a, b, l1, l0], a, normal, side: 1.0 });
        out.push(Strip { ring: vec![a, r0, r1, b], a, normal, side: -1.0 });
    }
    out
}

/// The part of convex `ring` inside convex `region`, both counter-clockwise.
fn within(ring: &[P2], region: &[P2]) -> Vec<P2> {
    let mut part = ring.to_vec();
    for (a, b) in geom::ring_edges(region) {
        part = geom::clip(&part, |q| (b - a).cross(q - a));
        if part.len() < 3 {
            return Vec::new();
        }
    }
    part
}

/// A path's top over its host's whole top `whole`: each piece of it under the path, with the plane of its top (the
/// ground's, raised by the path's offset and tilted across) and the plane it is tilted from (the ground's, raised).
pub fn pieces(t: &Toposolid, spec: &PathSpec, whole: &super::pieces::Pieces) -> Vec<(Vec<P2>, Plane, Plane)> {
    let k = spec.cross_slope / 100.0;
    let mut out = Vec::new();
    for strip in strips(spec) {
        // How the top falls across this strip: one way, or from the centreline down on both sides.
        let fall = if spec.crown { -k.abs() * strip.side } else { k };
        let tilt = Plane { z: -fall * strip.a.dot(strip.normal), g: strip.normal * fall };
        for (_, (ring, plane)) in whole.near(&super::pieces::extent(&strip.ring)) {
            let part = within(ring, &strip.ring);
            if part.len() >= 3 && geom::area(&part).abs() > 1e-6 {
                let base = Plane { z: plane.z + t.offset, g: plane.g };
                out.push((part, Plane { z: base.z + tilt.z, g: base.g + tilt.g }, base));
            }
        }
    }
    out
}

/// What [`Model::check`] holds a path's own to.
pub fn check(m: &Model, who: &str, t: &Toposolid, spec: &PathSpec) -> Result<(), String> {
    if t.host.is_none() {
        return Err(format!("{who}: a path is a sub-division's: a toposolid of its own has none"));
    }
    if !(spec.width.is_finite() && spec.width > 0.0 && spec.width <= MAX_WIDTH) {
        return Err(format!("{who}: a path is over 0 and up to {MAX_WIDTH} mm wide, not {}", spec.width));
    }
    if !(spec.cross_slope.is_finite() && spec.cross_slope.abs() <= MAX_CROSS_SLOPE) {
        return Err(format!("{who}: a path's cross slope is -{MAX_CROSS_SLOPE} to {MAX_CROSS_SLOPE} %, not {}", spec.cross_slope));
    }
    if spec.centreline.len() < 2 || spec.centreline.len() > MAX_CENTRELINE {
        return Err(format!("{who}: a path's centreline has 2 to {MAX_CENTRELINE} points, not {}", spec.centreline.len()));
    }
    if spec.centreline.iter().any(|q| !(q.is_finite() && q.0.abs() <= MAX_COORD && q.1.abs() <= MAX_COORD)) {
        return Err(format!("{who}: a point of its centreline is no place in the model"));
    }
    if let Some(w) = spec.centreline.windows(2).find(|w| w[0].dist(w[1]) <= TOL) {
        return Err(format!("{who}: two points of its centreline are one, at ({:.0}, {:.0})", w[0].0, w[0].1));
    }
    // Its top may not come down through its own bottom on the low side.
    let fall = spec.cross_slope.abs() / 100.0 * spec.width / 2.0;
    let thickness = m.toposolid_thickness(t) + t.offset.max(0.0);
    if fall >= thickness {
        return Err(format!(
            "{who}: its cross slope takes its edge {} mm down, and it is {} mm thick: a gentler slope, a narrower path or a thicker type",
            hundredth(fall),
            hundredth(thickness)
        ));
    }
    for (side, curb) in [("left", &spec.curbs.left), ("right", &spec.curbs.right)] {
        if let Some(curb) = curb {
            check_curb(m, &format!("{who}: its {side} curb"), curb)?;
        }
    }
    Ok(())
}

/// What a curb is held to.
pub fn check_curb(m: &Model, who: &str, curb: &Curb) -> Result<(), String> {
    for (what, v) in [("height", curb.height), ("width", curb.width)] {
        if !(v.is_finite() && v > 0.0 && v <= MAX_CURB) {
            return Err(format!("{who} has a `{what}` of {v} mm: over 0, up to {MAX_CURB}"));
        }
    }
    if !(curb.reveal.is_finite() && curb.reveal >= 0.0 && curb.reveal <= curb.height) {
        return Err(format!("{who} has a `reveal` of {} mm: 0 up to its height, {}", curb.reveal, curb.height));
    }
    if !curb.material.is_empty() && !m.materials.contains_key(&curb.material) {
        return Err(format!("{who}: the project has no material `{}`", curb.material.chars().take(80).collect::<String>()));
    }
    if curb.ramps.len() > MAX_RAMPS {
        return Err(format!("{who} has {} ramps, more than {MAX_RAMPS}", curb.ramps.len()));
    }
    if let Some(r) = curb
        .ramps
        .iter()
        .find(|r| !(r.at.is_finite() && r.at >= 0.0 && r.at <= MAX_COORD && r.width.is_finite() && r.width > 0.0 && r.width <= MAX_WIDTH))
    {
        return Err(format!("{who} has a ramp at {} mm, {} mm wide: `at` is 0 or more along its edge, `width` over 0", r.at, r.width));
    }
    Ok(())
}

/// A curb's run: the curb, the line of the edge it stands against (in plan, as the curb runs), and the side of that
/// line it stands on (1 to its left, -1 to its right).
pub struct Run<'a> {
    pub curb: &'a Curb,
    pub line: Vec<P2>,
    pub side: f64,
}

/// The curbs of sub-division `t`, each as a run: a path's along its edges, and those along its outline's edges.
pub fn runs(t: &Toposolid) -> Vec<Run<'_>> {
    let mut out = Vec::new();
    if let Some(spec) = &t.path {
        if let (Some(curb), Some(line)) = (&spec.curbs.left, offset(&spec.centreline, spec.width / 2.0)) {
            out.push(Run { curb, line, side: 1.0 });
        }
        if let (Some(curb), Some(line)) = (&spec.curbs.right, offset(&spec.centreline, -spec.width / 2.0)) {
            out.push(Run { curb, line, side: -1.0 });
        }
    }
    let n = t.boundary.len();
    for e in &t.curbs {
        if n < 3 || e.from >= n || e.to >= n {
            continue;
        }
        // Round the outline, which runs counter-clockwise: outside is to its right.
        let count = if e.to > e.from { e.to - e.from } else { n - e.from + e.to };
        let line: Vec<P2> = (0..=count).filter_map(|k| t.boundary.get((e.from + k) % n).copied()).collect();
        if line.len() >= 2 {
            out.push(Run { curb: &e.curb, line, side: -1.0 });
        }
    }
    out
}

/// One straight stretch of a curb, ready to draw: its foot against the path's edge from `a` to `b` (each with the
/// path's top there), the corners of its outer edge `a_out` and `b_out` in plan, and how far its top stands over the
/// path at each end.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub a_out: P2,
    pub b_out: P2,
    pub reveal: [f64; 2],
    pub height: f64,
    pub profile: CurbProfile,
}

/// How far a curb's top stands over the path `s` mm along its edge: its reveal, less where a ramp drops it. `rise` is
/// the length over which a dropped kerb comes back up to the full reveal.
fn reveal_at(curb: &Curb, s: f64, rise: f64) -> f64 {
    let mut least = curb.reveal;
    for r in &curb.ramps {
        let off = ((s - r.at).abs() - r.width / 2.0).max(0.0);
        let here = if rise > 0.0 {
            (off / rise).min(1.0) * curb.reveal
        } else if off > 0.0 {
            curb.reveal
        } else {
            0.0
        };
        least = least.min(here);
    }
    least
}

/// The curbs of sub-division `t` as stretches: each run cut at its corners, where a ramp starts and ends, and where it
/// passes through another path of the same toposolid, which it stops for.
pub fn stretches(m: &Model, t: &Toposolid) -> Vec<Stretch> {
    let Some(host) = topo::host_of(m, t) else { return Vec::new() };
    let all = runs(t);
    if all.is_empty() {
        return Vec::new();
    }
    // The path's top along its edge: the piece of it there, or the ground beside it where the edge is the outline's.
    let own = topo::top(m, t);
    let height = |q: P2| {
        own.iter()
            .filter(|(ring, _)| crate::site::ground::in_convex(ring, q))
            .map(|(_, plane)| plane.at(q))
            .fold(None, |best: Option<f64>, z| Some(best.map_or(z, |b| b.max(z))))
    };
    // Where curbs stop: the other sub-divisions of the same toposolid (a crossing path, a paved area).
    let others: Vec<&Toposolid> = topo::subdivisions_of(m, host).into_iter().filter(|x| !std::ptr::eq(*x, t) && *x != t).collect();
    let stops = |q: P2| others.iter().any(|o| geom::contains(&o.boundary, q));
    // A dropped kerb comes up at the slope the project's building code allows a ramp.
    let slope = m.rules::<crate::codes::checks::RampRules>().slope_max;
    let mut out = Vec::new();
    for run in &all {
        let rise = if slope > 0.0 { run.curb.reveal / (slope / 100.0) } else { 0.0 };
        let Some(outer) = offset(&run.line, run.side * run.curb.width) else { continue };
        let mut along = 0.0;
        for i in 0..run.line.len().saturating_sub(1) {
            let (Some(&a), Some(&b), Some(&ao), Some(&bo)) = (run.line.get(i), run.line.get(i + 1), outer.get(i), outer.get(i + 1)) else {
                continue;
            };
            let len = a.dist(b);
            if len <= TOL {
                continue;
            }
            // Cut where a ramp's flat and its slopes start and end, and where another path's outline is crossed.
            let mut cuts: Vec<f64> = vec![0.0, 1.0];
            for r in &run.curb.ramps {
                for edge in [r.at - r.width / 2.0 - rise, r.at - r.width / 2.0, r.at + r.width / 2.0, r.at + r.width / 2.0 + rise] {
                    let f = (edge - along) / len;
                    if f > 1e-9 && f < 1.0 - 1e-9 {
                        cuts.push(f);
                    }
                }
            }
            // The curb is a strip from the path's edge out: cut where either side of it meets another's outline.
            for o in &others {
                for (c, d) in geom::ring_edges(&o.boundary) {
                    for (p, q) in [(a, b), (ao, bo)] {
                        if let Some(x) = geom::line_intersection(p, q, c, d).filter(|x| geom::dist_to_segment(*x, c, d) <= 1e-6) {
                            let f = (x - p).dot(q - p) / (q - p).dot(q - p).max(1e-12);
                            if f > 1e-9 && f < 1.0 - 1e-9 {
                                cuts.push(f);
                            }
                        }
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|x, y| (*x - *y).abs() * len <= TOL);
            for pair in cuts.windows(2) {
                let (f0, f1) = (pair[0], pair[1]);
                let (p, q) = (a + (b - a) * f0, a + (b - a) * f1);
                // It stops where its own body, half way across it, lies in another path or paved area.
                let f = (f0 + f1) / 2.0;
                let middle = (a + (b - a) * f + ao + (bo - ao) * f) * 0.5;
                if stops(middle) {
                    continue;
                }
                // Read a hair inside the path, where the edge is its own.
                let inner = |x: P2| x + (ao - a).unit() * -0.02;
                let (Some(zp), Some(zq)) = (height(inner(p)).or(height(p)), height(inner(q)).or(height(q))) else { continue };
                out.push(Stretch {
                    a: [p.0, p.1, zp],
                    b: [q.0, q.1, zq],
                    a_out: ao + (bo - ao) * f0,
                    b_out: ao + (bo - ao) * f1,
                    reveal: [reveal_at(run.curb, along + f0 * len, rise), reveal_at(run.curb, along + f1 * len, rise)],
                    height: run.curb.height,
                    profile: run.curb.profile,
                });
            }
            along += len;
        }
    }
    out
}

/// How long sub-division `t`'s curbs are, mm in plan.
pub fn length(m: &Model, t: &Toposolid) -> f64 {
    stretches(m, t).iter().map(|s| P2(s.a[0], s.a[1]).dist(P2(s.b[0], s.b[1]))).sum()
}

/// A stretch as triangles, closed: its section swept from one end to the other. The section stands on the path's edge:
/// its inner face to the path, its top `reveal` over the path there, its foot `height` under its top.
pub fn solid(s: &Stretch) -> Vec<[[f64; 3]; 3]> {
    let (a, b) = (P2(s.a[0], s.a[1]), P2(s.b[0], s.b[1]));
    // The section at an end: corners from the inner foot up the face, across the top and down the back, as (how far
    // out, 0 to 1; how high over the path).
    let section = |reveal: f64| -> Vec<(f64, f64)> {
        let foot = reveal - s.height;
        let face: Vec<(f64, f64)> = match s.profile {
            CurbProfile::Square => vec![(0.0, reveal)],
            // Leaning back from the path's top to the curb's, a quarter of its width.
            CurbProfile::Splayed => vec![(0.0, 0.0f64.min(reveal)), (0.25, reveal)],
            // Upright for the lower half of what shows, leaning back over the upper.
            CurbProfile::HalfBattered => vec![(0.0, reveal / 2.0), (0.15, reveal)],
        };
        let mut pts = vec![(0.0, foot)];
        pts.extend(face);
        pts.extend([(1.0, reveal), (1.0, foot)]);
        pts
    };
    let at = |inner: P2, outer: P2, z: f64, (out, up): (f64, f64)| {
        let q = inner + (outer - inner) * out;
        [q.0, q.1, z + up]
    };
    let (sa, sb) = (section(s.reveal[0]), section(s.reveal[1]));
    if sa.len() != sb.len() || sa.len() < 3 {
        return Vec::new();
    }
    let ra: Vec<[f64; 3]> = sa.iter().map(|c| at(a, s.a_out, s.a[2], *c)).collect();
    let rb: Vec<[f64; 3]> = sb.iter().map(|c| at(b, s.b_out, s.b[2], *c)).collect();
    let n = ra.len();
    let mut tris = Vec::new();
    // Which way round the section runs seen from its start: the faces are turned to look outward.
    let along = [s.b[0] - s.a[0], s.b[1] - s.a[1]];
    let out = [s.a_out.0 - s.a[0], s.a_out.1 - s.a[1]];
    let left = along[0] * out[1] - along[1] * out[0] > 0.0;
    let mut push = |t: [[f64; 3]; 3]| {
        // A corner standing on another (a dropped kerb's top on the path's) makes a triangle of no area: left out.
        let (u, v) = ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        if n[0] * n[0] + n[1] * n[1] + n[2] * n[2] > 1e-6 {
            tris.push(if left { [t[0], t[2], t[1]] } else { t });
        }
    };
    for i in 0..n {
        let j = (i + 1) % n;
        push([ra[i], rb[i], rb[j]]);
        push([ra[i], rb[j], ra[j]]);
    }
    for i in 1..n - 1 {
        push([ra[0], ra[i], ra[i + 1]]);
        push([rb[0], rb[i + 1], rb[i]]);
    }
    tris
}

/// A curb read from a command's parameters, over `base` where it changes one.
fn curb_param(c: &str, v: &Value, base: Option<&Curb>) -> Result<Curb, String> {
    let mut now = serde_json::to_value(base.cloned().unwrap_or_default()).map_err(|e| bad(c, e))?;
    match v {
        Value::Bool(true) => {}
        Value::Object(o) => {
            if let Some(k) = o.keys().find(|k| !["height", "width", "reveal", "profile", "material", "ramps"].contains(&k.as_str())) {
                return Err(bad(c, format!("a curb has height, width, reveal, profile, material and ramps, not `{k}`")));
            }
            for (k, val) in o {
                now[k] = val.clone();
            }
        }
        _ => {
            return Err(bad(
                c,
                "a curb is true (150 wide, 300 deep, 150 over the path) or {height?, width?, reveal?, profile?, material?, ramps?}",
            ));
        }
    }
    serde_json::from_value(now).map_err(|_| {
        bad(c, "a curb's height, width and reveal are mm, its profile square, splayed or half_battered, its ramps [{at, width}]")
    })
}

/// A path's curbs read from `curbs`: {left?, right?}, each a curb, true, or null for none.
fn curbs_param(c: &str, p: &Value, base: &Curbs) -> Result<Curbs, String> {
    let mut out = base.clone();
    match p.get("curbs") {
        v if absent(v) => {}
        Some(Value::Object(o)) => {
            if let Some(k) = o.keys().find(|k| !["left", "right"].contains(&k.as_str())) {
                return Err(bad(c, format!("`curbs` is {{left?, right?}}, not `{k}`")));
            }
            for (key, slot) in [("left", &mut out.left), ("right", &mut out.right)] {
                match o.get(key) {
                    None => {}
                    Some(Value::Null | Value::Bool(false)) => *slot = None,
                    Some(v) => *slot = Some(curb_param(c, v, slot.as_ref())?),
                }
            }
        }
        _ => return Err(bad(c, "`curbs` is {left?, right?}, each a curb, true for one as it comes, or null for none")),
    }
    Ok(out)
}

/// The outline a path's centreline gives, or why it gives none; and that it lies on the toposolid.
fn derived(c: &str, name: &str, host: &Toposolid, spec: &PathSpec) -> Result<Vec<P2>, String> {
    let at = |q: P2| format!("({:.0}, {:.0})", q.0, q.1);
    let Some(ring) = outline(&spec.centreline, spec.width) else {
        let sharp = spec.centreline.get(1).copied().unwrap_or_default();
        return Err(bad(
            c,
            format!("the centreline turns back on itself too sharply for a path {} mm wide, near {}", spec.width, at(sharp)),
        ));
    };
    if let Some(x) = crossing(&ring) {
        return Err(bad(c, format!("the path's outline crosses itself at {}: a wider turn, or a narrower path", at(x))));
    }
    let on =
        |q: P2| geom::contains(&host.boundary, q) || geom::ring_edges(&host.boundary).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
    let in_hole = |q: P2| host.openings.iter().any(|o| geom::contains(o, q));
    if let Some(q) = ring.iter().find(|q| !on(**q) || in_hole(**q)) {
        return Err(bad(c, format!("Path {name} runs outside its toposolid at {}", at(*q))));
    }
    for (a, b) in geom::ring_edges(&ring) {
        for (p, q) in std::iter::once(&host.boundary).chain(&host.openings).flat_map(|r| geom::ring_edges(r)) {
            let side = |u: P2, v: P2, w: P2| (v - u).cross(w - u);
            if (side(a, b, p) > 1e-6) != (side(a, b, q) > 1e-6)
                && (side(p, q, a) > 1e-6) != (side(p, q, b) > 1e-6)
                && let Some(x) = geom::line_intersection(a, b, p, q)
                && x.dist(a) > TOL
                && x.dist(b) > TOL
            {
                return Err(bad(c, format!("Path {name} runs outside its toposolid at {}", at(x))));
            }
        }
    }
    Ok(ring)
}

/// What a path command tells of sub-division `id`.
fn told(m: &Model, id: Id, t: &Toposolid) -> Value {
    let (lo, hi) = m.toposolid_range(t);
    let run: f64 = t.path.as_ref().map_or(0.0, |s| s.centreline.windows(2).map(|w| w[0].dist(w[1])).sum());
    json!({
        "id": id,
        "name": t.name,
        "area_m2": m2(geom::area(&t.boundary).abs()),
        "length": hundredth(run),
        "curb_m": (length(m, t) / 10.0).round() / 100.0,
        "top": [hundredth(lo), hundredth(hi)],
        "boundary": t.boundary,
    })
}

/// The `path` command.
pub fn path(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "path";
    only(c, p, &["host", "centreline", "boundary", "sketch", "width", "offset", "cross_slope", "crown", "type", "curbs", "name"])?;
    let host_id = element_id(
        c,
        &s.model,
        p.get("host").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`host`, the toposolid the path lies on, is required"))?,
    )?;
    let Some(Element::Toposolid(host)) = s.model.elements.get(host_id).cloned() else {
        return Err(bad(c, format!("`host`: {host_id} is not a toposolid")));
    };
    if host.host.is_some() {
        return Err(bad(c, format!("{host_id} is a sub-division: a path lies on the toposolid it divides")));
    }
    // An area path is a sub-division as it is: its outline given or sketched.
    if absent(p.get("centreline")) {
        if absent(p.get("boundary")) && absent(p.get("sketch")) {
            return Err(bad(c, "give `centreline` [[x, y], …] and `width`, or an area's `boundary` or `sketch`"));
        }
        for k in ["width", "cross_slope", "crown", "curbs"] {
            if !absent(p.get(k)) {
                return Err(bad(
                    c,
                    format!("`{k}` is a centreline path's: an area path has an outline (curbs go on its edges with `curb`)"),
                ));
            }
        }
        let mut q = json!({"id": host_id});
        for k in ["boundary", "sketch", "type", "offset", "name"] {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                q[k] = v.clone();
            }
        }
        return crate::site::subdivide::subdivide(s, &q).map_err(|e| e.replacen("subdivide", c, 1));
    }
    if !absent(p.get("boundary")) || !absent(p.get("sketch")) {
        return Err(bad(c, "give `centreline` and `width`, or `boundary`, not both"));
    }
    let centreline = points(c, p, "centreline")?;
    let width = num(c, p, "width")?.ok_or_else(|| bad(c, "`width`, how wide the path is, mm, is required with `centreline`"))?;
    let spec = PathSpec {
        centreline,
        width,
        cross_slope: num(c, p, "cross_slope")?.unwrap_or(0.0),
        crown: flag(c, p, "crown")?,
        curbs: curbs_param(c, p, &Curbs::default())?,
    };
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None => {
            let word = s.model.language.word(bimcraft_i18n::msg!("Path"));
            let taken: std::collections::BTreeSet<&str> = s
                .model
                .elements
                .values()
                .filter_map(|e| match e {
                    Element::Toposolid(t) => Some(t.name.as_str()),
                    _ => None,
                })
                .collect();
            (1..).map(|k| format!("{word} {k}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
        }
    };
    let solid = Toposolid {
        type_name: string(c, p, "type")?.unwrap_or_else(|| host.type_name.clone()),
        level: host.level,
        boundary: Vec::new(),
        openings: Vec::new(),
        offset: num(c, p, "offset")?.unwrap_or(0.0),
        shape: Default::default(),
        interval: host.interval,
        pattern_origin: host.pattern_origin,
        pattern_angle: host.pattern_angle,
        pattern_scale: Default::default(),
        pattern_lock: None,
        name: name.clone(),
        params: Default::default(),
        host: Some(s.model.guid(host_id)),
        labels: Vec::new(),
        smooth: false,
        excavated_by: Vec::new(),
        dug_open: Vec::new(),
        filled_under: Vec::new(),
        graded_from: None,
        flat_bottom: None,
        path: Some(spec.clone()),
        curbs: Vec::new(),
        flat_top: None,
    };
    check(&s.model, &format!("path {name}"), &solid, &spec).map_err(|e| bad(c, e))?;
    let boundary = derived(c, &name, &host, &spec)?;
    let id = s.model_mut().insert(Element::Toposolid(Toposolid { boundary, ..solid }));
    match s.model.elements.get(id) {
        Some(Element::Toposolid(t)) => Ok(told(&s.model, id, t)),
        _ => Err(bad(c, "the path went missing as it was made")),
    }
}

/// A path's own given anew by `modify {id, path: {...}}`: what is given laid over what it has, and its outline worked
/// out again from its centreline.
pub fn modify(s: &mut Session, c: &str, id: Id, patch: &Value) -> Result<(), String> {
    let Some(Element::Toposolid(t)) = s.model.elements.get(id).cloned() else {
        return Err(bad(c, format!("{id} is not a path")));
    };
    let Some(now) = t.path.clone() else {
        return Err(bad(c, format!("{id} is not a path by its centreline: an area's outline is edited (`edit_boundary`)")));
    };
    let Some(o) = patch.as_object() else {
        return Err(bad(c, "`path` is {centreline?, width?, cross_slope?, crown?, curbs?}"));
    };
    if let Some(k) = o.keys().find(|k| !["centreline", "width", "cross_slope", "crown", "curbs"].contains(&k.as_str())) {
        return Err(bad(c, format!("`path` has centreline, width, cross_slope, crown and curbs, not `{k}`")));
    }
    let spec = PathSpec {
        centreline: if absent(patch.get("centreline")) { now.centreline.clone() } else { points(c, patch, "centreline")? },
        width: num(c, patch, "width")?.unwrap_or(now.width),
        cross_slope: num(c, patch, "cross_slope")?.unwrap_or(now.cross_slope),
        crown: if absent(patch.get("crown")) { now.crown } else { flag(c, patch, "crown")? },
        curbs: curbs_param(c, patch, &now.curbs)?,
    };
    let Some(host) = topo::host_of(&s.model, &t).cloned() else {
        return Err(bad(c, format!("{id}'s toposolid is gone")));
    };
    check(&s.model, &format!("path {}", t.name), &t, &spec).map_err(|e| bad(c, e))?;
    let boundary = derived(c, &t.name, &host, &spec)?;
    if let Some(Element::Toposolid(x)) = s.model_mut().elements.get_mut(id) {
        x.boundary = boundary;
        x.path = Some(spec);
    }
    Ok(())
}

/// The `curb` command: a curb along edges of a sub-division's outline, or taken off them.
pub fn curb(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "path_curb";
    only(c, p, &["id", "edges", "from", "to", "remove", "height", "width", "reveal", "profile", "material", "ramps"])?;
    let id =
        element_id(c, &s.model, p.get("id").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`id`, the path or paved area, is required"))?)?;
    let Some(Element::Toposolid(t)) = s.model.elements.get(id).cloned() else {
        return Err(bad(c, format!("{id} is not a toposolid's sub-division")));
    };
    if t.host.is_none() {
        return Err(bad(c, format!("{id} is a toposolid of its own: a curb runs along a sub-division's edge (a path, a paved area)")));
    }
    let n = t.boundary.len();
    let mut curbs = t.curbs.clone();
    if flag(c, p, "remove")? {
        curbs.clear();
    } else {
        // The edges: all round, or from one corner to another.
        let corner = |key: &str| -> Result<Option<usize>, String> {
            match num(c, p, key)? {
                None => Ok(None),
                Some(v) if v >= 0.0 && v.fract() == 0.0 && (v as usize) < n => Ok(Some(v as usize)),
                Some(v) => Err(bad(c, format!("`{key}` is a corner of its outline, 0 to {}, not {v}", n.saturating_sub(1)))),
            }
        };
        let (from, to) = match (corner("from")?, corner("to")?) {
            (Some(a), Some(b)) => (a, b),
            (None, None) => (0, 0),
            _ => return Err(bad(c, "give `from` and `to`, two corners of its outline, or neither for all the way round")),
        };
        let mut body = json!({});
        for k in ["height", "width", "reveal", "profile", "material", "ramps"] {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                body[k] = v.clone();
            }
        }
        let curb = curb_param(c, &body, None)?;
        check_curb(&s.model, "the curb", &curb).map_err(|e| bad(c, e))?;
        if curbs.len() >= 64 {
            return Err(bad(c, "it has 64 curbs already: take them off first (`remove`)"));
        }
        curbs.push(EdgeCurb { from, to, curb });
    }
    if let Some(Element::Toposolid(x)) = s.model_mut().elements.get_mut(id) {
        x.curbs = curbs;
    }
    match s.model.elements.get(id) {
        Some(Element::Toposolid(t)) => {
            Ok(json!({"id": id, "curbs": t.curbs.len(), "curb_m": (length(&s.model, t) / 10.0).round() / 100.0}))
        }
        _ => Err(bad(c, "the sub-division went missing")),
    }
}

/// The `terrace` command: level sub-divisions between lines drawn across a slope, and a retaining wall along each line.
pub fn terrace(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "terrace";
    only(c, p, &["host", "lines", "heights", "type", "walls", "wall_type", "top_offset", "embed", "name"])?;
    let host_id = element_id(
        c,
        &s.model,
        p.get("host").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`host`, the toposolid to terrace, is required"))?,
    )?;
    let Some(Element::Toposolid(host)) = s.model.elements.get(host_id).cloned() else {
        return Err(bad(c, format!("`host`: {host_id} is not a toposolid")));
    };
    if host.host.is_some() {
        return Err(bad(c, format!("{host_id} is a sub-division: terrace the toposolid it divides")));
    }
    let lines: Vec<Vec<P2>> = match p.get("lines") {
        Some(Value::Array(a)) if (2..=64).contains(&a.len()) => a
            .iter()
            .map(|l| serde_json::from_value::<Vec<P2>>(l.clone()).ok().filter(|l| (2..=MAX_CENTRELINE).contains(&l.len())))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| bad(c, "each of `lines` is [[x, y], …], two points or more"))?,
        _ => return Err(bad(c, "`lines` is 2 to 64 lines across the slope, each [[x, y], …]: a terrace lies between each two")),
    };
    if lines.iter().flatten().any(|q| !(q.is_finite() && q.0.abs() <= MAX_COORD && q.1.abs() <= MAX_COORD)) {
        return Err(bad(c, "a point of `lines` is no place in the model"));
    }
    let heights: Vec<f64> = match p.get("heights") {
        Some(Value::Array(a)) if a.len() + 1 == lines.len() => a
            .iter()
            .map(|v| v.as_f64().filter(|z| z.is_finite() && z.abs() <= MAX_COORD))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| bad(c, "each of `heights` is a height in the project, mm"))?,
        _ => {
            return Err(bad(
                c,
                format!(
                    "`heights` is the level of each terrace, mm in the project: {} of them, one between each two lines",
                    lines.len() - 1
                ),
            ));
        }
    };
    let at = |q: P2| format!("({:.0}, {:.0})", q.0, q.1);
    let base = string(c, p, "name")?.unwrap_or_else(|| s.model.language.word(bimcraft_i18n::msg!("Terrace")).to_string());
    let mut terraces: Vec<Id> = Vec::new();
    for (k, pair) in lines.windows(2).enumerate() {
        // Between the two lines: one out and the other back, whichever way round they were drawn.
        let ring: Vec<P2> = pair[0].iter().chain(pair[1].iter().rev()).copied().collect();
        let ring = if crossing(&ring).is_some() { pair[0].iter().chain(pair[1].iter()).copied().collect() } else { ring };
        if let Some(x) = crossing(&ring) {
            return Err(bad(c, format!("lines {k} and {} cross at {}: a terrace lies between two lines that do not meet", k + 1, at(x))));
        }
        let mut q = json!({"id": host_id, "boundary": ring, "name": format!("{base} {}", k + 1)});
        if let Some(t) = p.get("type").filter(|v| !v.is_null()) {
            q["type"] = t.clone();
        }
        let made = crate::site::subdivide::subdivide(s, &q).map_err(|e| e.replacen("subdivide", c, 1))?;
        let id: Id = serde_json::from_value(made["id"].clone()).map_err(|_| bad(c, "the terrace came back with no id"))?;
        if let (Some(Element::Toposolid(t)), Some(z)) = (s.model_mut().elements.get_mut(id), heights.get(k)) {
            t.flat_top = Some(*z);
        }
        terraces.push(id);
    }
    // A retaining wall along each line, its top at the higher ground beside it and its foot under the lower.
    let mut walls: Vec<Value> = Vec::new();
    let build = match p.get("walls") {
        v if absent(v) => true,
        _ => flag(c, p, "walls")?,
    };
    if build {
        for line in &lines {
            let longest = line.windows(2).map(|w| w[0].dist(w[1])).fold(0.0, f64::max).max(1.0);
            let mut q = json!({"host": host_id, "line": line, "step": longest, "bottom": "stepped"});
            for (from, to) in [("wall_type", "type"), ("top_offset", "top_offset"), ("embed", "embed")] {
                if let Some(v) = p.get(from).filter(|v| !v.is_null()) {
                    q[to] = v.clone();
                }
            }
            let made = crate::site::retaining::retaining_wall(s, &q).map_err(|e| e.replacen("retaining_wall", c, 1))?;
            walls.extend(made["walls"].as_array().cloned().unwrap_or_default());
        }
    }
    Ok(json!({"terraces": terraces, "walls": walls, "heights": heights}))
}
