//! A run that follows the ground: its plan line is stored, its heights never are. Each of its points stands `depth` under
//! the top of its host toposolid, measured to its centre line (so pipes of any size at one depth meet), and its 3D line breaks wherever its plan line crosses an
//! edge of the ground's top, and editing the ground moves it. Its ends' heights are what joints and the solver see; its
//! body, its length and what the 3D view draws follow the ground between them ([irrigation](../../../../docs/areas/irrigation.md)).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Model, Run};
use crate::site::ground::Ground;
use crate::view3d::{dot, sub, unit};

type P3 = [f64; 3];

/// The deepest a run may follow the ground, mm: a cap, deeper than any trench a garden is dug for.
pub const MAX_DEPTH: f64 = 5000.0;

/// How a run follows the ground: its centre line `depth` mm under toposolid `host`'s top.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    pub host: Guid,
    pub depth: f64,
}

/// The ground of `f`'s host, with its sub-divisions; none when the host is no toposolid of the model. Kept by what it is made
/// of (the toposolids and the levels, each as it is now): every height of every pipe asks for it.
fn ground(m: &Model, f: &Follow) -> Option<Arc<Ground>> {
    let id = m.elements.id(f.host)?;
    if !matches!(m.elements.get(id), Some(Element::Toposolid(_))) {
        return None;
    }
    let look = m.lookup();
    let made_of = look.rare("toposolid").chain(look.levels()).filter_map(|x| Some((x, m.elements.revision(x)?))).collect();
    Some(m.derived.ground(id, made_of, || Ground::of(m, Some(id))))
}

/// The points of `r`'s plan line where the ground under it breaks, its ends first and last, each with how far along it is.
fn stations(g: &Ground, r: &Run) -> Vec<(f64, P2)> {
    let (a, b) = (r.start, r.end);
    let len = a.dist(b);
    let mut out = vec![(0.0, a)];
    if len > crate::model::TOL {
        let u = P2((b.0 - a.0) / len, (b.1 - a.1) / len);
        // A break within a millimetre of an end, or of the last, is that point.
        for d in g.breaks(a, b) {
            if d > 1.0 && d < len - 1.0 && out.last().is_none_or(|(last, _)| d - last > 1.0) {
                out.push((d, P2(a.0 + u.0 * d, a.1 + u.1 * d)));
            }
        }
        out.push((len, b));
    }
    out
}

/// The heights of `r`'s centre line at its start and its end, where it follows the ground: `depth` under it. None where it
/// doesn't follow, or the ground isn't under an end.
pub fn ends(m: &Model, r: &Run) -> Option<[f64; 2]> {
    let f = r.follow.as_ref()?;
    let g = ground(m, f)?;
    let z = |q: P2| g.height(q).map(|h| h - f.depth);
    Some([z(r.start)?, z(r.end)?])
}

/// `r`'s centre line in 3D where it follows the ground: its start, a point at every break of the ground under it, its end.
/// None where it doesn't follow, or the ground isn't under a point of it.
pub fn line(m: &Model, r: &Run) -> Option<Vec<P3>> {
    let f = r.follow.as_ref()?;
    let g = ground(m, f)?;
    stations(&g, r).into_iter().map(|(_, q)| g.height(q).map(|h| [q.0, q.1, h - f.depth])).collect()
}

/// The centre line run `id` (`e`) is drawn along where it follows the ground: [`line`] cut back to the fittings at its ends.
pub fn path(m: &Model, id: crate::model::Id, e: &Element) -> Option<Vec<[f64; 3]>> {
    let r = e.run().filter(|r| r.follow.is_some())?;
    let line = line(m, r)?;
    let [a, b] = crate::routing::fitting::cuts(m, id);
    Some(trimmed(&line, a, b))
}

/// The centre line of run `e`, whole: along the ground where it follows it, else from its start straight to its end.
pub fn course(m: &Model, e: &Element) -> Option<Vec<P3>> {
    let g = m.run_geom(e)?;
    Some(e.run().and_then(|r| line(m, r)).filter(|l| l.len() > 1).unwrap_or_else(|| vec![g.a, g.b]))
}

/// The point `along` mm along `course`; its last past its end.
pub fn at(course: &[P3], along: f64) -> Option<P3> {
    let mut left = along;
    for w in course.windows(2) {
        let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
        let len = dist3(*a, *b);
        if left <= len && len > 1e-9 {
            return Some(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * (left / len).max(0.0)));
        }
        left -= len;
    }
    course.last().copied()
}

/// How high `course`, straight in plan, stands over plan point `p`, taken onto its line; none on a line that stands upright.
pub fn height(course: &[P3], p: P2) -> Option<f64> {
    let (first, last) = (course.first()?, course.last()?);
    let (a, d) = (P2(first[0], first[1]), P2(last[0] - first[0], last[1] - first[1]));
    let len = d.length();
    if len <= crate::model::TOL {
        return None;
    }
    let along = |q: &P3| (P2(q[0], q[1]) - a).dot(d) / len;
    let s = ((p - a).dot(d) / len).clamp(0.0, len);
    course.windows(2).find_map(|w| {
        let (u, v) = (w.first()?, w.get(1)?);
        let (s0, s1) = (along(u), along(v));
        (s <= s1 + 1e-9 && s1 - s0 > 1e-9).then(|| u[2] + (v[2] - u[2]) * ((s - s0) / (s1 - s0)).clamp(0.0, 1.0))
    })
}

/// The unit directions out of a run's ends along `course`, away from it: at its start, and at its end.
pub fn ways(course: &[P3]) -> [P3; 2] {
    let way = |from: Option<&P3>, to: Option<&P3>| from.zip(to).map_or([0.0; 3], |(a, b)| unit(sub(*b, *a)));
    [way(course.get(1), course.first()), way(course.len().checked_sub(2).and_then(|i| course.get(i)), course.last())]
}

/// Where on a run's `course` point `p` lies nearest.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// How far along it that is, mm.
    pub along: f64,
    /// How far `p` is from it, mm.
    pub off: f64,
    /// The way it runs there.
    pub way: P3,
}

/// The place on `course` nearest `p`, the first of several; none on a line of no length.
pub fn place(course: &[P3], p: P3) -> Option<Place> {
    let mut best: Option<Place> = None;
    let mut before = 0.0;
    for w in course.windows(2) {
        let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
        let len = dist3(*a, *b);
        if len > 1e-9 {
            let way = unit(sub(*b, *a));
            let s = dot(sub(p, *a), way).clamp(0.0, len);
            let off = dist3(p, std::array::from_fn(|k| a[k] + way[k] * s));
            if best.is_none_or(|x| off < x.off - 1e-9) {
                best = Some(Place { along: before + s, off, way });
            }
        }
        before += len;
    }
    best
}

/// The length of a 3D polyline, mm.
pub fn length(pts: &[[f64; 3]]) -> f64 {
    pts.windows(2).filter_map(|w| w.first().zip(w.get(1))).map(|(a, b)| dist3(*a, *b)).sum()
}

/// `pts` with `from` mm taken off its start and `to` off its end, along it: where a fitting cuts a following run back.
pub fn trimmed(pts: &[[f64; 3]], from: f64, to: f64) -> Vec<[f64; 3]> {
    fn cut_start(pts: &[[f64; 3]], mut d: f64) -> Vec<[f64; 3]> {
        for (i, w) in pts.windows(2).enumerate() {
            let (Some(a), Some(b)) = (w.first(), w.get(1)) else { break };
            let l = dist3(*a, *b);
            if d < l || i + 2 == pts.len() {
                let t = if l > 1e-9 { (d / l).clamp(0.0, 1.0) } else { 0.0 };
                let p = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                return std::iter::once(p).chain(pts[i + 1..].iter().copied()).collect();
            }
            d -= l;
        }
        pts.to_vec()
    }
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let head = cut_start(pts, from.max(0.0));
    let mut back: Vec<[f64; 3]> = head.into_iter().rev().collect();
    back = cut_start(&back, to.max(0.0));
    back.reverse();
    back
}

/// What's wrong with `r` following the ground, said of `who`: a depth outside 0–5 m, a host that is no toposolid, or a
/// stretch of its line with no ground under it.
pub fn check(m: &Model, who: &str, category: &str, r: &Run) -> Result<(), String> {
    let Some(f) = &r.follow else { return Ok(()) };
    if !matches!(category, "irrigationpipe" | "pipe") {
        return Err(format!("{who}: only an irrigation pipe or a pipe follows the ground, not a {category}"));
    }
    if !f.depth.is_finite() || !(0.0..=MAX_DEPTH).contains(&f.depth) {
        return Err(format!("{who}: it follows the ground at a depth from 0 to {MAX_DEPTH} mm, not {}", f.depth));
    }
    let Some(g) = ground(m, f) else {
        return Err(format!("{who}: it follows the ground of {}, which is no toposolid of the project", f.host));
    };
    let st = stations(&g, r);
    // Each break and the middle of each stretch between two: the ground is one plane between breaks.
    let mut probes: Vec<P2> = st.iter().map(|(_, q)| *q).collect();
    probes.extend(st.windows(2).filter_map(|w| w.first().zip(w.get(1))).map(|(a, b)| P2((a.1.0 + b.1.0) / 2.0, (a.1.1 + b.1.1) / 2.0)));
    if let Some(q) = probes.into_iter().find(|q| g.height(*q).is_none()) {
        return Err(format!(
            "{who}: it leaves its ground at ({}, {}): draw it over the toposolid it follows, or stop it following (`follow: null`)",
            crate::commands::hundredth(q.0),
            crate::commands::hundredth(q.1)
        ));
    }
    Ok(())
}

/// Whether `e` is a run that follows the ground.
pub fn follows(e: &Element) -> bool {
    e.run().is_some_and(|r| r.follow.is_some())
}

/// Whether `c` is a fitting of a run that follows the ground.
pub fn fits(m: &Model, c: &crate::model::Component) -> bool {
    c.fitting.as_ref().is_some_and(|f| f.joins.iter().flatten().any(|g| m.elements.get(*g).is_some_and(follows)))
}

/// How far apart two points in space are, mm.
fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()
}

/// The runs of `m` that follow the ground, where `ids` (what a command touched) may have moved it: every one, when one of
/// `ids` is a toposolid or is gone (a sub-division moves its host's top, and a deleted element's category isn't known);
/// none otherwise.
pub fn followers(m: &Model, ids: &std::collections::BTreeSet<crate::model::Id>) -> std::collections::BTreeSet<crate::model::Id> {
    let ground = ids.iter().any(|id| matches!(m.elements.get(*id), Some(Element::Toposolid(_)) | None));
    if !ground {
        return Default::default();
    }
    m.elements.iter().filter(|(_, e)| e.run().is_some_and(|r| r.follow.is_some())).map(|(id, _)| *id).collect()
}

/// The folds of the ground that runs following it can't take: where its line turns by more than its segment bends over
/// the shorter of the two stretches on either side (a flexible segment's least radius, `Segment::flexible` times its
/// outside diameter), or at all where its segment is rigid. Each says where, by how much and what to do.
pub fn warnings(m: &Model) -> Vec<String> {
    let mut out = Vec::new();
    for (id, e) in m.elements.iter() {
        let Some(r) = e.run().filter(|r| r.follow.is_some()) else { continue };
        let (Some(t), Some(line)) = (m.run_type(e), line(m, r)) else { continue };
        let sec = m.run_section(r, t);
        // Its size's segment; a run of no size of its own, its preference's first.
        let segment = t.routing.as_ref().and_then(|p| {
            let segments = m.segments(p.carrier);
            let found = match sec.dn {
                Some(dn) => p.segment_for(&segments, dn).map(|(name, s)| (name.to_string(), s.flexible)),
                None => None,
            };
            found.or_else(|| {
                let name = &p.segments.first()?.segment;
                segments.get(name).map(|s| (name.clone(), s.flexible))
            })
        });
        let name = segment.as_ref().map_or_else(|| format!("type `{}`", r.type_name), |(n, _)| n.clone());
        for w in line.windows(3) {
            let (Some(a), Some(b), Some(c)) = (w.first(), w.get(1), w.get(2)) else { continue };
            let (u, v) = (std::array::from_fn::<f64, 3, _>(|k| b[k] - a[k]), std::array::from_fn::<f64, 3, _>(|k| c[k] - b[k]));
            let (lu, lv) = (dist3(*a, *b), dist3(*b, *c));
            if lu <= 1e-9 || lv <= 1e-9 {
                continue;
            }
            let cos = ((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (lu * lv)).clamp(-1.0, 1.0);
            let theta = cos.acos().to_degrees();
            if theta < crate::routing::solve::STRAIGHT {
                continue;
            }
            let at = format!("({}, {})", crate::commands::hundredth(b[0]), crate::commands::hundredth(b[1]));
            let shown = (theta * 10.0).round() / 10.0;
            match segment.as_ref().and_then(|(_, f)| *f) {
                Some(ratio) => {
                    let radius = ratio * sec.width;
                    let allowed = if radius > 0.0 { (lu.min(lv) / radius).to_degrees() } else { f64::INFINITY };
                    if theta > allowed {
                        out.push(format!(
                            "irrigation pipe {}: the ground folds {shown}° at {at}; {name} bends {}° there: split the pipe at the fold so a \
                             fitting takes it, or lay it where the ground folds less",
                            m.shown(id),
                            (allowed * 10.0).round() / 10.0
                        ));
                    }
                }
                None => out.push(format!(
                    "irrigation pipe {}: the ground folds {shown}° at {at}, and {name} is rigid and never bends: split the pipe at the \
                     fold so a fitting takes it",
                    m.shown(id)
                )),
            }
        }
    }
    out
}

/// `follow` as a command gives it: {host, depth}, the host an element's id or GUID; null, none.
pub fn param(m: &Model, v: &serde_json::Value) -> Result<Option<Follow>, String> {
    if v.is_null() {
        return Ok(None);
    }
    let o = v.as_object().ok_or("`follow` is {host, depth}: the toposolid to follow and how deep the pipe's centre line lies, mm")?;
    if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "host" | "depth")) {
        return Err(format!("`follow` takes `host` and `depth`, not `{k}`"));
    }
    let host = match o.get("host") {
        Some(serde_json::Value::Number(n)) => {
            let id = n.as_u64().ok_or("`follow.host` is a toposolid's id or GUID")?;
            m.elements.guid(id).ok_or_else(|| format!("`follow.host`: no element {id}"))?
        }
        Some(serde_json::Value::String(s)) => match s.parse::<crate::model::Id>() {
            Ok(id) => m.elements.guid(id).ok_or_else(|| format!("`follow.host`: no element {id}"))?,
            Err(_) => serde_json::from_value(serde_json::Value::String(s.clone()))
                .map_err(|_| format!("`follow.host`: `{s}` is no id or GUID"))?,
        },
        _ => return Err("`follow.host` is the toposolid to follow, by its id or GUID".into()),
    };
    let depth = o.get("depth").and_then(serde_json::Value::as_f64).ok_or("`follow.depth` is how deep the pipe's centre line lies, mm")?;
    Ok(Some(Follow { host, depth }))
}

/// How deep point `p` lies under the top of toposolid `host`, mm; none where `host` isn't over it, or it isn't between the
/// ground and [`MAX_DEPTH`] under it.
pub fn depth_of(m: &Model, host: crate::model::Id, p: P3) -> Option<f64> {
    let top = ground(m, &Follow { host: m.guid(host), depth: 0.0 })?.height(P2(p[0], p[1]))?;
    let depth = ((top - p[2]) * 1e6).round() / 1e6;
    (0.0..=MAX_DEPTH).contains(&depth).then_some(depth)
}

/// The ground a pipe drawn from `q` follows: the toposolid whose top is highest there, or a sub-division's own ground (it
/// follows the ground and its sub-divisions together). None where no toposolid lies under `q`.
pub fn host_at(m: &Model, q: P2) -> Option<crate::model::Id> {
    let (id, _, _) = Ground::of(m, None).at(q)?;
    match m.elements.get(id) {
        Some(Element::Toposolid(t)) => match t.host.and_then(|h| m.elements.id(h)) {
            Some(host) => Some(host),
            None => Some(id),
        },
        _ => None,
    }
}
