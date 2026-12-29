//! A toposolid's contour lines and their labels: the heights its type's Contour Display (or its own interval) draws, the
//! lines where its top crosses each, and the elevations Label Contours writes across them
//! ([the site](../../../../docs/areas/site.md#contours)).

use std::f64::consts::PI;

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, id_opt, only, point_opt};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{
    ContourLabel, ContourRange, ContourSub, Element, MAX_CONTOUR_SEGMENTS, MAX_CONTOURS, MAX_COORD, MIN_CONTOUR_INTERVAL, Model, TOL,
    Toposolid,
};

/// The most contour labels a toposolid holds, and the most rows a type's Contour Display has.
pub const MAX_LABELS: usize = 200;
pub const MAX_ROWS: usize = 50;

/// One height's contour lines: where a toposolid's top crosses `z`, as segments in plan, drawn in `sub`.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub z: f64,
    /// Its height as its type's datum counts it: what a label prints.
    pub height: f64,
    pub sub: ContourSub,
    pub lines: Vec<(P2, P2)>,
}

/// An elevation Label Contours writes: at `at`, its baseline turned `angle` radians counter-clockwise from +x, reading `z`
/// (mm, the project's z); `label` is the place of the label line it is of in the toposolid's `labels`, and `sub` the
/// subcategory of the contour it labels.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelAt {
    pub at: P2,
    pub angle: f64,
    pub z: f64,
    /// The height it reads: `z` as the type's datum counts it.
    pub height: f64,
    pub label: usize,
    pub sub: ContourSub,
}

/// An error saying what to fix, unless `rows` are a Contour Display a toposolid type may have: at most [`MAX_ROWS`], each
/// from a `start` to a `stop` no lower, in mm within the model's reach, and every `interval` at least
/// [`MIN_CONTOUR_INTERVAL`] unless the row draws a `single` line.
pub fn check_rows(who: &str, rows: &[ContourRange]) -> Result<(), String> {
    if rows.len() > MAX_ROWS {
        return Err(format!("{who}: its Contour Display has {} rows; it has {MAX_ROWS} at most", rows.len()));
    }
    for (i, r) in rows.iter().enumerate() {
        let what = format!("{who}: Contour Display row {}", i + 1);
        for (name, v) in [("start", r.start), ("stop", r.stop), ("interval", r.interval)] {
            if !(v.is_finite() && v.abs() <= MAX_COORD) {
                return Err(format!("{what}: its {name} is {v}; give mm"));
            }
        }
        if r.stop < r.start {
            return Err(format!("{what}: it stops at {} mm, under where it starts, {} mm", r.stop, r.start));
        }
        if !r.single && r.interval < MIN_CONTOUR_INTERVAL {
            return Err(format!(
                "{what}: its interval is {} mm; draw a line every {MIN_CONTOUR_INTERVAL} mm at least, or make it a single line",
                r.interval
            ));
        }
    }
    Ok(())
}

/// The heights a toposolid whose top runs from `lo` to `hi` draws contour lines at, lowest first, each with its
/// subcategory: its type's `rows`, or with none, every multiple of `interval` in Primary Contours.
pub fn levels(rows: &[ContourRange], interval: f64, lo: f64, hi: f64) -> Vec<(f64, ContourSub)> {
    // NaN or infinite ends, or none between them: no heights.
    if !(lo.is_finite() && hi.is_finite() && lo < hi) {
        return Vec::new();
    }
    let mut out: Vec<(f64, ContourSub)> = Vec::new();
    // A row from `start` every `step` up to `stop`, from the first above `lo`: never more than the cap, never past `hi`.
    let run = |out: &mut Vec<(f64, ContourSub)>, start: f64, step: f64, stop: f64, sub: ContourSub| {
        let k0 = ((lo - start) / step).floor().max(0.0);
        if !k0.is_finite() {
            return;
        }
        for i in 0..MAX_CONTOURS.saturating_mul(2) {
            let z = start + (k0 + i as f64) * step;
            if !z.is_finite() || z > stop || z >= hi || out.len() >= MAX_CONTOURS {
                return;
            }
            if z > lo && !out.iter().any(|(y, _)| (y - z).abs() <= 1e-6) {
                out.push((z, sub));
            }
        }
    };
    if !rows.iter().any(|r| r.on) {
        if interval.is_finite() && interval > 0.0 {
            // Every multiple of it, below 0 too: from the one at or under `lo`.
            run(&mut out, (lo / interval).floor() * interval, interval, f64::INFINITY, ContourSub::Primary);
        }
        return out;
    }
    for r in rows.iter().filter(|r| r.on && r.start.is_finite() && r.stop.is_finite()) {
        if out.len() >= MAX_CONTOURS {
            break;
        }
        if r.single {
            if r.start > lo && r.start < hi && !out.iter().any(|(y, _)| (y - r.start).abs() <= 1e-6) {
                out.push((r.start, r.sub));
            }
        } else if r.interval.is_finite() && r.interval > 0.0 {
            run(&mut out, r.start, r.interval, r.stop, r.sub);
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Where toposolid `t`'s contours count their heights from, mm in the project's z: its type's datum
/// ([`crate::model::ContourDatum`]), 0 unless the type says otherwise.
pub fn datum(m: &Model, t: &Toposolid) -> f64 {
    use crate::coordinates::Origin;
    use crate::model::ContourOrigin;
    let d = m.types.toposolid.get(&t.type_name).map(|x| x.contour_datum).unwrap_or_default();
    // Where that origin's own zero stands: heights are never scaled, so it is the project's z that it reads as 0.
    let origin = match d.origin {
        ContourOrigin::Internal => 0.0,
        ContourOrigin::Level => m.elevation(t.level),
        ContourOrigin::Base => -m.frames().elevation(0.0, Origin::Base),
        ContourOrigin::Survey => -m.frames().elevation(0.0, Origin::Survey),
    };
    let zero = origin + d.at;
    if zero.is_finite() { zero } else { 0.0 }
}

/// Toposolid `t`'s contour lines, lowest first: where its own top ([`crate::site::topo::top`]) crosses each of its
/// [`levels`].
pub fn lines(m: &Model, t: &Toposolid) -> Vec<Contour> {
    lines_on(m, t, &crate::site::topo::top(m, t))
}

/// [`lines`] of `t`, whose top is `top`.
fn lines_on(m: &Model, t: &Toposolid, top: &crate::site::pieces::Pieces) -> Vec<Contour> {
    if top.is_empty() {
        return Vec::new();
    }
    // Each piece's lowest and highest, and its place among them.
    let mut spans: Vec<(f64, f64, usize)> = top
        .iter()
        .enumerate()
        .map(|(i, (ring, plane))| {
            let (lo, hi) = ring.iter().map(|q| plane.at(*q)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
            (lo, hi, i)
        })
        .collect();
    let (lo, hi) = spans.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| (lo.min(s.0), hi.max(s.1)));
    if !(lo.is_finite() && hi.is_finite()) {
        return Vec::new();
    }
    let rows = m.types.toposolid.get(&t.type_name).map(|x| x.contours.as_slice()).unwrap_or(&[]);
    // The rows' heights and the interval's multiples are the datum's: counted from it, drawn where they stand.
    let zero = datum(m, t);
    let mut out: Vec<Contour> = Vec::new();
    let mut drawn = 0usize;
    // The heights come lowest first: each looks only at the pieces it may cross, those begun and not yet over.
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut coming = spans.into_iter().peekable();
    let mut open: Vec<(usize, f64)> = Vec::new();
    for (height, sub) in levels(rows, t.interval, lo - zero, hi - zero) {
        let z = height + zero;
        if drawn >= MAX_CONTOUR_SEGMENTS {
            break;
        }
        while let Some((_, hi, i)) = coming.next_if(|s| s.0 <= z) {
            open.push((i, hi));
        }
        open.retain(|(_, hi)| *hi >= z);
        open.sort_unstable_by_key(|(i, _)| *i);
        let mut segs: Vec<(P2, P2)> = Vec::new();
        for (ring, plane) in open.iter().filter_map(|(i, _)| top.get(*i)) {
            let n = ring.len();
            if n < 2 {
                continue;
            }
            let mut hits: Vec<P2> = Vec::new();
            for i in 0..n {
                let (Some(a), Some(b)) = (ring.get(i), ring.get((i + 1) % n)) else {
                    continue;
                };
                let za = plane.at(*a) - z;
                let zb = plane.at(*b) - z;
                if (za < 0.0) != (zb < 0.0) {
                    let den = za - zb;
                    if den != 0.0 {
                        let s = za / den;
                        hits.push(P2(a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s));
                    }
                }
            }
            if let [p, q] = hits.as_slice()
                && p.dist(*q) > TOL
            {
                segs.push((*p, *q));
                drawn += 1;
                if drawn >= MAX_CONTOUR_SEGMENTS {
                    break;
                }
            }
        }
        if !segs.is_empty() {
            out.push(Contour { z, height, sub, lines: segs });
        }
    }
    out
}

/// Toposolid `t`'s contour lines as a view draws them: its [`lines`], less where something digs the ground open
/// ([`crate::site::excavate::Pits`]), whose lines would hang over the pit.
pub fn shown(m: &Model, t: &Toposolid) -> Vec<Contour> {
    clear_of_pits(m, t, lines(m, t))
}

/// [`shown`] of `t`, which stands for toposolid `id` as an edit would leave it.
pub(crate) fn shown_as(m: &Model, id: crate::ids::Id, t: &Toposolid) -> Vec<Contour> {
    clear_of_pits(m, t, lines_on(m, t, &crate::site::topo::top_as(m, id, t)))
}

/// `out`, contour lines of `t`, but for what of them lies over its open pits.
fn clear_of_pits(m: &Model, t: &Toposolid, mut out: Vec<Contour>) -> Vec<Contour> {
    if out.is_empty() {
        return out;
    }
    let pits = crate::site::excavate::Pits::of(m, t);
    for c in &mut out {
        c.lines =
            c.lines.iter().flat_map(|&(a, b)| pits.clear(a, b).into_iter().map(move |(s, e)| (a + (b - a) * s, a + (b - a) * e))).collect();
    }
    out.retain(|c| !c.lines.is_empty());
    out
}

/// The elevations toposolid `t`'s labels write: one where each label line crosses one of its contour lines.
pub fn labels(m: &Model, t: &Toposolid) -> Vec<LabelAt> {
    let contours = shown(m, t);
    if contours.is_empty() || t.labels.is_empty() {
        return Vec::new();
    }
    let top = crate::site::topo::top(m, t);
    let cap = MAX_LABELS.saturating_mul(64);
    let mut out: Vec<LabelAt> = Vec::new();
    for (i, label) in t.labels.iter().enumerate() {
        if out.len() >= cap {
            break;
        }
        for contour in &contours {
            for &(p, q) in &contour.lines {
                if out.len() >= cap {
                    break;
                }
                let Some(at) = segment_crossing(label.a, label.b, p, q) else {
                    continue;
                };
                let d = q - p;
                let base = d.1.atan2(d.0);
                let mut angle = if label.right_reading {
                    half_turn(base)
                } else {
                    match gradient_at(&top, at) {
                        Some(g) if g.length() > 1e-12 => {
                            let up = P2(-base.sin(), base.cos());
                            let dot = up.dot(g);
                            if dot > 0.0 {
                                base
                            } else if dot < 0.0 {
                                base + PI
                            } else {
                                half_turn(base)
                            }
                        }
                        _ => half_turn(base),
                    }
                };
                angle = full_turn(angle);
                // A crossing at the joint of two of a contour's segments is one place: written once.
                if out.iter().any(|l| l.label == i && l.z == contour.z && l.at.dist(at) <= TOL) {
                    continue;
                }
                out.push(LabelAt { at, angle, z: contour.z, height: contour.height, label: i, sub: contour.sub });
            }
        }
    }
    out
}

/// Toposolid `t`'s label lines within `reach` mm of `at`, nearest first, by their place in its `labels`: what Tab steps
/// through there. A label's elevations are written along its line, so near the line is near them.
pub fn labels_near(t: &Toposolid, at: P2, reach: f64) -> Vec<usize> {
    let mut near: Vec<(usize, f64)> = t
        .labels
        .iter()
        .enumerate()
        .map(|(i, l)| (i, crate::geom::dist_to_segment(at, l.a, l.b)))
        .filter(|(_, d)| d.is_finite() && *d <= reach)
        .collect();
    near.sort_by(|x, y| x.1.total_cmp(&y.1));
    near.into_iter().map(|(i, _)| i).collect()
}

/// `label_contours`: a label line across a toposolid's contours, or its labels taken away.
pub fn label_contours(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "label_contours";
    only(c, p, &["id", "from", "to", "right_reading", "remove", "clear"])?;
    let key = id_opt(c, p, "id")?.ok_or_else(|| bad(c, "`id`, the toposolid, is required"))?;
    let id = s.model.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    let mut new = match s.model.elements.get(id) {
        Some(Element::Toposolid(t)) => t.clone(),
        _ => return Err(bad(c, format!("{id} is not a toposolid"))),
    };
    let from_given = !absent(p.get("from"));
    let to_given = !absent(p.get("to"));
    let remove_given = !absent(p.get("remove"));
    let clear = flag(c, p, "clear")?;
    if clear {
        if from_given || to_given || remove_given {
            return Err(bad(c, "give `from` and `to`, `remove` or `clear`, not more than one"));
        }
        new.labels.clear();
        s.model_mut().elements.insert(id, Element::Toposolid(new));
        return Ok(json!({"id": id, "labels": 0}));
    }
    if remove_given {
        if from_given || to_given {
            return Err(bad(c, "give `from` and `to`, `remove` or `clear`, not more than one"));
        }
        let n = match p.get("remove") {
            Some(v) => v
                .as_u64()
                .and_then(|x| usize::try_from(x).ok())
                .ok_or_else(|| bad(c, format!("`remove` must be a label line's whole number 0 or more, got {v}")))?,
            None => return Err(bad(c, "`remove` needs a label line's number")),
        };
        if n >= new.labels.len() {
            return Err(bad(c, format!("there is no label line {n} to remove; the toposolid has {}", new.labels.len())));
        }
        new.labels.remove(n);
        let count = new.labels.len();
        s.model_mut().elements.insert(id, Element::Toposolid(new));
        return Ok(json!({"id": id, "labels": count}));
    }
    let (Some(from), Some(to)) = (point_opt(c, p, "from")?, point_opt(c, p, "to")?) else {
        return Err(bad(c, "give `from` and `to`, `remove` or `clear`"));
    };
    if from.dist(to) <= TOL {
        return Err(bad(c, "the label line's `from` and `to` are the same place; make it longer"));
    }
    let right_reading = flag(c, p, "right_reading")?;
    new.labels.push(ContourLabel { a: from, b: to, right_reading, ..Default::default() });
    let i = new.labels.len().saturating_sub(1);
    s.model_mut().elements.insert(id, Element::Toposolid(new.clone()));
    let written = labels(&s.model, &new).into_iter().filter(|l| l.label == i).count();
    Ok(json!({"id": id, "labels": new.labels.len(), "written": written}))
}

/// Where segments `a`–`b` and `c`–`d` cross, ends included within 1e-9 of their parameter ranges; none when parallel.
fn segment_crossing(a: P2, b: P2, c: P2, d: P2) -> Option<P2> {
    let r = b - a;
    let s = d - c;
    let den = r.cross(s);
    let scale = r.length() * s.length();
    if scale.is_nan() || scale <= 0.0 || den.abs() <= 1e-12 * scale {
        return None;
    }
    let ca = c - a;
    let t = ca.cross(s) / den;
    let u = ca.cross(r) / den;
    if !(-1e-9..=1.0 + 1e-9).contains(&t) || !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    Some(a + r * t.clamp(0.0, 1.0))
}

/// The gradient of the top piece at `x`, or over one within 1e-6 of its edge.
fn gradient_at(top: &[crate::site::topo::Piece], x: P2) -> Option<P2> {
    for (ring, plane) in top {
        if geom::contains(ring, x) || near_ring(ring, x) {
            return Some(plane.g);
        }
    }
    None
}

fn near_ring(ring: &[P2], x: P2) -> bool {
    let n = ring.len();
    if n < 2 {
        return false;
    }
    for i in 0..n {
        let (Some(a), Some(b)) = (ring.get(i), ring.get((i + 1) % n)) else {
            continue;
        };
        if geom::dist_to_segment(x, *a, *b) <= 1e-6 {
            return true;
        }
    }
    false
}

/// An angle normalised into (-π/2, π/2].
fn half_turn(a: f64) -> f64 {
    let r = a.rem_euclid(PI);
    if r > PI / 2.0 { r - PI } else { r }
}

/// An angle normalised into (-π, π].
fn full_turn(a: f64) -> f64 {
    let r = a.rem_euclid(2.0 * PI);
    if r > PI { r - 2.0 * PI } else { r }
}
