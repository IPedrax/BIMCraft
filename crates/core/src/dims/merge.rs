//! Merge Dimension Strings: several aligned or linear dimensions of one view, whose lines are parallel, made one string that
//! measures to everything they did ([the desktop](../../../../docs/areas/desktop.md)).

use super::SAME_PLACE;
use crate::commands::segment_of;
use crate::dims::DimString;
use crate::geom::{self, P2};
use crate::model::{DimKind, Dimension, Element, Id, Lock, Model, Reference, SegmentText};

/// What merging comes to.
#[derive(Debug)]
pub struct Merged {
    /// The dimension that stays, whose line the string takes: the one nearest what they measure.
    pub id: Id,
    pub dimension: Dimension,
    /// The others, which go.
    pub gone: Vec<Id>,
    /// Locks and equalities that could not stay: a segment another reference now divides, or kept equal with others.
    pub released: usize,
}

/// A dimension's five texts.
type Texts = [String; 5];

/// Segment `i`'s texts, its own or its dimension's.
fn texts_of(d: &Dimension, i: usize) -> Texts {
    ["prefix", "suffix", "above", "below", "replace"].map(|f| d.text(i, f).to_string())
}

fn whole_texts(d: &Dimension) -> Texts {
    [&d.prefix, &d.suffix, &d.above, &d.below, &d.replace].map(Clone::clone)
}

/// How far dimension line `d`, running `n`, lies from the lines and points `refs` measures to: the sum of the ways to each, and,
/// where two lines cross them alike, of the ways to their middles.
fn away(m: &Model, d: &Dimension, n: P2, refs: &[Reference]) -> (f64, f64) {
    let off = |p: P2| (p - d.at).dot(n.perp());
    refs.iter().filter_map(|r| crate::drawing_plane::reference(m, d.view, r).ok()).fold((0.0, 0.0), |(near, mid), (a, b)| {
        let (x, y) = (off(a), off(b));
        let gap = if x * y <= 0.0 { 0.0 } else { x.abs().min(y.abs()) };
        (near + gap, mid + ((x + y) / 2.0).abs())
    })
}

/// Dimensions `ids` merged, without changing the model; why they can't be.
pub fn merge(m: &Model, ids: &[Id]) -> Result<Merged, String> {
    let mut dims: Vec<(Id, &Dimension)> = Vec::new();
    for &id in ids {
        match m.elements.get(id) {
            Some(Element::Dimension(d)) => {
                if !matches!(d.kind, DimKind::Aligned | DimKind::Linear) || d.alignment {
                    return Err(format!("dimension {} isn't an aligned or a linear one: only their strings merge", m.shown(id)));
                }
                if !dims.iter().any(|(seen, _)| *seen == id) {
                    dims.push((id, d));
                }
            }
            Some(e) => return Err(format!("{} {} isn't a dimension", e.category(), m.shown(id))),
            None => return Err(format!("no element {id}")),
        }
    }
    let Some(&(_, first)) = dims.first().filter(|_| dims.len() > 1) else { return Err("give two dimensions or more".into()) };
    let way = |id: Id, d: &Dimension| m.measured_along(d).ok_or_else(|| format!("dimension {} measures nothing now", m.shown(id)));
    let (first_id, along) = (dims[0].0, way(dims[0].0, first)?);
    for &(id, d) in &dims[1..] {
        if (d.view.unwrap_or(d.level), d.ceiling) != (first.view.unwrap_or(first.level), first.ceiling) {
            return Err(format!("dimensions {} and {} are in different views", m.shown(first_id), m.shown(id)));
        }
        if !geom::parallel(P2(0.0, 0.0), along, P2(0.0, 0.0), way(id, d)?) {
            return Err(format!(
                "dimension {}'s line isn't parallel to dimension {}'s: only parallel ones merge",
                m.shown(id),
                m.shown(first_id)
            ));
        }
    }
    // The line nearest what all of them measure is the string's.
    let all: Vec<Reference> = dims.iter().flat_map(|(_, d)| d.refs.iter().copied()).collect();
    let far: Vec<(f64, f64)> = dims.iter().map(|(_, d)| away(m, d, along, &all)).collect();
    let nearest = (0..dims.len())
        .min_by(|&a, &b| {
            let ((x, xm), (y, ym)) = (far[a], far[b]);
            if (x - y).abs() > SAME_PLACE { x.total_cmp(&y) } else { xm.total_cmp(&ym) }
        })
        .unwrap_or(0);
    let keeper = dims.remove(nearest);
    dims.insert(0, keeper);
    let (id, kept) = keeper;
    // Every reference once. One of another string that stands where one already measured to does would make a segment of nothing.
    let mut out = kept.clone();
    let mut refs = kept.refs.clone();
    for (_, d) in &dims[1..] {
        out.refs.clone_from(&refs);
        let taken: Vec<f64> = m.stations(&out).1.iter().map(|s| s.0).collect();
        let mut theirs = (*d).clone();
        (theirs.at, theirs.kind, theirs.orient) = (kept.at, kept.kind, kept.orient);
        // Along the string's own way, which its references set and not these.
        let here = stations_along(m, &theirs, along, kept.at);
        for (r, s) in theirs.refs.iter().zip(here) {
            if !refs.contains(r) && !s.is_some_and(|s| taken.iter().any(|t| (t - s).abs() <= SAME_PLACE)) {
                refs.push(*r);
                out.gaps.extend(d.gaps.iter().filter(|g| g.of == *r));
            }
        }
    }
    out.refs = refs;
    if m.measured_along(&out).is_none_or(|n| !geom::parallel(P2(0.0, 0.0), along, P2(0.0, 0.0), n)) {
        return Err("what they measure doesn't make one string".into());
    }
    let (_, now) = m.stations(&out);
    // Locks and texts follow the pair of references each was between; what another reference now divides, or what was kept equal
    // to segments that had others beside them, is let go.
    let mut released = 0;
    (out.locked, out.texts, out.equal, out.equality) = (Vec::new(), Vec::new(), false, false);
    let continuous = dims.iter().all(|(_, d)| m.dimension_type(d).string == DimString::Continuous);
    let same_texts = dims.iter().all(|(_, d)| whole_texts(d) == whole_texts(kept));
    if continuous && !same_texts {
        for t in [&mut out.prefix, &mut out.suffix, &mut out.above, &mut out.below, &mut out.replace] {
            t.clear();
        }
    }
    for (_, d) in &dims {
        let (_, was) = m.stations(d);
        let segment = |i: usize| segment_of(&now, &was.get(i)?.2, &was.get(i + 1)?.2);
        released += usize::from(d.equal);
        for l in &d.locked {
            match segment(l.segment) {
                Some(s) if out.locked.iter().any(|x| x.segment == s) => {}
                Some(s) => out.locked.push(Lock { segment: s, length: l.length }),
                None => released += 1,
            }
        }
        if !continuous {
            continue;
        }
        for i in 0..was.len().saturating_sub(1) {
            let Some(s) = segment(i).filter(|s| !out.texts.iter().any(|t| t.segment == *s)) else { continue };
            let own = d.texts.iter().find(|t| t.segment == i);
            let [prefix, suffix, above, below, replace] = if same_texts {
                own.map(|t| [&t.prefix, &t.suffix, &t.above, &t.below, &t.replace].map(Clone::clone)).unwrap_or_default()
            } else {
                texts_of(d, i)
            };
            let t = SegmentText { segment: s, prefix, suffix, above, below, replace, offset: None };
            if t != (SegmentText { segment: s, ..SegmentText::default() }) {
                out.texts.push(t);
            }
        }
    }
    out.locked.sort_by_key(|l| l.segment);
    out.texts.sort_by_key(|t| t.segment);
    Ok(Merged { id, dimension: out, gone: dims[1..].iter().map(|(id, _)| *id).collect(), released })
}

/// How far along `n` from `at` each of `d`'s references crosses the line there, in their own order; none where one can't be found.
fn stations_along(m: &Model, d: &Dimension, n: P2, at: P2) -> Vec<Option<f64>> {
    let n = if n.0 < -1e-9 || (n.0.abs() <= 1e-9 && n.1 < 0.0) { n * -1.0 } else { n };
    d.refs
        .iter()
        .map(|r| {
            let (a, b) = crate::drawing_plane::reference(m, d.view, r).ok()?;
            let c = if a.dist(b) <= 1e-9 { a } else { geom::line_intersection(at, at + n, a, b).unwrap_or(a) };
            Some((c - at).dot(n))
        })
        .collect()
}
