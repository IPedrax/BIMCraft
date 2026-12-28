//! What a drag of a shape's points would change: the creases it leaves and, on a toposolid, its contour lines, each only where
//! they are not as they stand now. A big survey's are found on the ground round the points moved ([`around`]) and not on all
//! of it: a triangulation is the same wherever its corners are ([`crate::triangulation`]), so a patch of the ground cut out
//! round a point has the ground's own triangles, but along the cut. Where the patch can't answer, all of it does.

use std::collections::HashSet;

use crate::geom::{self, P2};
use crate::ids::Id;
use crate::model::{Element, Floor, Model, Shape, ShapePoint, SplitLine, TOL, Toposolid};
use crate::view3d::P3;

/// What a held shape would change, in the model.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub creases: Vec<[P3; 2]>,
    pub contours: Vec<[P3; 2]>,
}

/// The creases and contour lines of a shape as it stands, for [`change`] to tell what a held one alters: asked for only where
/// the patch round what moved can't say.
pub struct Whole {
    pub lines: Vec<[P3; 2]>,
    pub contours: Vec<[P3; 2]>,
}

/// Shapes of fewer points are worked out whole.
const FEWEST: usize = 1500;
/// The most points a drag may move and be worked out round them.
const MOST_MOVED: usize = 64;

/// What `held`, the shape a drag would leave element `id` with, changes of `was`, what it is; `whole` gives `was`'s lines, where
/// all of them are needed.
pub fn change(m: &Model, id: Id, was: &Floor, held: &Floor, whole: impl FnOnce() -> Whole) -> Change {
    if let Some(patch) = around(was, held) {
        // Worked out aside: a drag's hundreds of patches would push what is kept of whole grounds out.
        return patch.change(&Model { derived: m.derived.aside(), ..m.clone() }, id);
    }
    let whole = whole();
    Change { creases: fresh(&whole.lines, m.shape_creases(held)), contours: fresh(&whole.contours, contour_lines(m, id, held)) }
}

/// The contour lines of toposolid `id` as `f` shapes it, in the model, where a view draws them: none over an open pit, and none
/// for a floor or a roof.
pub fn contour_lines(m: &Model, id: Id, f: &Floor) -> Vec<[P3; 2]> {
    let Some(Element::Toposolid(t)) = m.elements.get(id) else { return Vec::new() };
    // Each field by name: a survey's own points are not copied to be left.
    let t = Toposolid {
        shape: f.shape.clone(),
        boundary: f.boundary.clone(),
        openings: f.openings.clone(),
        type_name: t.type_name.clone(),
        level: t.level,
        offset: t.offset,
        interval: t.interval,
        pattern_origin: t.pattern_origin,
        pattern_angle: t.pattern_angle,
        pattern_lock: t.pattern_lock.clone(),
        name: t.name.clone(),
        params: t.params.clone(),
        host: t.host,
        labels: Vec::new(),
        smooth: t.smooth,
        excavated_by: t.excavated_by.clone(),
        dug_open: t.dug_open.clone(),
        filled_under: t.filled_under.clone(),
        graded_from: t.graded_from,
        flat_bottom: t.flat_bottom,
        path: t.path.clone(),
        curbs: t.curbs.clone(),
        flat_top: t.flat_top,
    };
    crate::site::contours::shown_as(m, id, &t)
        .into_iter()
        .flat_map(|c| c.lines.into_iter().map(move |(a, b)| [[a.0, a.1, c.z], [b.0, b.1, c.z]]))
        .collect()
}

/// How far `p` lies from the segment from `a` to `b`, in space.
fn off(p: P3, [a, b]: &[P3; 2]) -> f64 {
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let long: f64 = d.iter().map(|v| v * v).sum();
    let t = if long > 0.0 { ((0..3).map(|k| (p[k] - a[k]) * d[k]).sum::<f64>() / long).clamp(0.0, 1.0) } else { 0.0 };
    (0..3).map(|k| (p[k] - a[k] - d[k] * t).powi(2)).sum::<f64>().sqrt()
}

/// Those of `new` that do not lie along `old`'s: neither one of them, either way round to the hundredth of a millimetre, nor
/// one cut elsewhere, as an even slope's lines are when its planes are merged another way.
fn fresh(old: &[[P3; 2]], new: Vec<[P3; 2]>) -> Vec<[P3; 2]> {
    let key = |[a, b]: &[P3; 2]| {
        let (a, b) = (a.map(|v| (v * 100.0).round() as i64), b.map(|v| (v * 100.0).round() as i64));
        if a <= b { (a, b) } else { (b, a) }
    };
    let have: HashSet<_> = old.iter().map(key).collect();
    let mut left: Vec<[P3; 2]> = new.iter().filter(|e| !have.contains(&key(e))).copied().collect();
    let now: HashSet<_> = new.iter().map(key).collect();
    let gone: Vec<&[P3; 2]> = old.iter().filter(|e| !now.contains(&key(e))).collect();
    // An edit leaves few of either: past that many, all of them count as changed.
    if left.len().saturating_mul(gone.len()) <= 1_000_000 {
        left.retain(|e| {
            let middle = [0, 1, 2].map(|k| (e[0][k] + e[1][k]) / 2.0);
            ![e[0], middle, e[1]].into_iter().all(|p| gone.iter().any(|g| off(p, g) <= 0.05))
        });
    }
    left
}

/// A ground round the points moved: as it is and as held, and those of its triangles that differ between the two, with the ones
/// beside them. These are the whole ground's own; the rest of the patch may be only its own, along the cut.
struct Patch {
    was: Floor,
    held: Floor,
    differ: Vec<[P2; 3]>,
}

impl Patch {
    /// What the held one changes, on the triangles that differ alone.
    fn change(&self, m: &Model, id: Id) -> Change {
        let bits = |p: P2| (p.0.to_bits(), p.1.to_bits());
        let side = |a: P2, b: P2| (bits(a).min(bits(b)), bits(a).max(bits(b)));
        let sides: HashSet<_> = self.differ.iter().flat_map(|t| geom::ring_edges(t).map(|(a, b)| side(a, b))).collect();
        let over = |p: P2| {
            self.differ.iter().any(|t| geom::contains(t, p) || geom::ring_edges(t).any(|(a, b)| geom::dist_to_segment(p, a, b) <= TOL))
        };
        let mut creases = fresh(&m.shape_creases(&self.was), m.shape_creases(&self.held));
        creases.retain(|[a, b]| sides.contains(&side(P2(a[0], a[1]), P2(b[0], b[1]))));
        let mut contours = fresh(&contour_lines(m, id, &self.was), contour_lines(m, id, &self.held));
        contours.retain(|[a, b]| over(P2((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0)));
        Change { creases, contours }
    }
}

/// A box in plan: its south-west and north-east.
type Box2 = (P2, P2);

fn inside((lo, hi): Box2, p: P2, by: f64) -> bool {
    p.0 > lo.0 + by && p.1 > lo.1 + by && p.0 < hi.0 - by && p.1 < hi.1 - by
}

fn boxed<'a>(points: impl IntoIterator<Item = &'a P2>) -> Box2 {
    points.into_iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
        (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
    })
}

/// `was` and `held`, cut down to a patch round the points that differ, whose triangles there are the whole shapes': none for a
/// small shape, one changed in many places, or where no patch well under the whole will do.
fn around(was: &Floor, held: &Floor) -> Option<Patch> {
    let (old, new) = (&was.shape.points, &held.shape.points);
    // A slope runs from the outline, which a patch hasn't.
    if new.len() < FEWEST || held.slope != 0.0 || was.boundary != held.boundary || was.openings != held.openings {
        return None;
    }
    // The points in their order, but for those changed: one given to a corner by the drag comes last.
    if new.len() < old.len() || new.len() - old.len() > MOST_MOVED {
        return None;
    }
    let mut moved: Vec<P2> = Vec::new();
    for (a, b) in old.iter().zip(new) {
        if a.at != b.at || a.z != b.z {
            moved.extend([a.at, b.at]);
            if moved.len() > 2 * MOST_MOVED {
                return None;
            }
        }
    }
    moved.extend(new.iter().skip(old.len()).map(|p| p.at));
    if moved.is_empty() || moved.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let all = boxed(held.boundary.iter().chain(new.iter().map(|p| &p.at)));
    let apart = ((all.1.0 - all.0.0) * (all.1.1 - all.0.1) / new.len() as f64).sqrt();
    let middle = boxed(&moved);
    let mut pad = 5.0 * apart;
    for _ in 0..5 {
        if !(pad.is_finite() && pad > 10.0 * TOL) {
            return None;
        }
        // On the whole's own grid: what is rounded to it falls the same way.
        let whole = |v: f64, from: f64| from + ((v - from) / 10.0).round() * 10.0;
        let round = |p: P2| P2(whole(p.0, all.0.0), whole(p.1, all.0.1));
        let cut = (round(P2(middle.0.0 - pad, middle.0.1 - pad)), round(P2(middle.1.0 + pad, middle.1.1 + pad)));
        let wide = (cut.1.0 - cut.0.0) * (cut.1.1 - cut.0.1);
        if wide > (all.1.0 - all.0.0) * (all.1.1 - all.0.1) / 4.0 {
            return None;
        }
        if let Some(found) = patch(was, held, &moved, cut) {
            return Some(found);
        }
        pad *= 2.0;
    }
    None
}

/// [`around`] within `cut`: none where a triangle that differs may not be the whole's.
fn patch(was: &Floor, held: &Floor, moved: &[P2], cut: Box2) -> Option<Patch> {
    let (lo, hi) = cut;
    let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)];
    // The outline within the box: the box itself, or what one run of the outline leaves of it.
    let crossed = |ring: &[P2]| geom::ring_edges(ring).filter(|(a, b)| within(cut, *a, *b).is_some()).count();
    let boundary = if crossed(&held.boundary) == 0 {
        if !geom::contains(&held.boundary, P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0)) {
            return None;
        }
        corners.to_vec()
    } else {
        // Once in and once out: an outline that comes back would be cut in parts.
        let ins =
            geom::ring_edges(&held.boundary).filter_map(|(a, b)| within(cut, a, b).map(|(p, q)| (p != a) as usize + (q != b) as usize));
        if ins.sum::<usize>() != 2 {
            return None;
        }
        let sides: [&dyn Fn(P2) -> f64; 4] = [&|p| p.0 - lo.0, &|p| p.1 - lo.1, &|p| hi.0 - p.0, &|p| hi.1 - p.1];
        sides.iter().fold(held.boundary.clone(), |ring, side| geom::clip(&ring, side))
    };
    if boundary.len() < 3 {
        return None;
    }
    let mut openings = Vec::new();
    for hole in &held.openings {
        if hole.iter().all(|p| inside(cut, *p, 10.0 * TOL)) {
            openings.push(hole.clone());
        } else if crossed(hole) > 0 || geom::contains(hole, lo) {
            return None;
        }
    }
    // The corners the cut made are none of the whole's.
    let mut made: Vec<P2> =
        boundary.iter().filter(|p| !(inside(cut, **p, TOL) && held.boundary.iter().any(|q| q.dist(**p) <= TOL))).copied().collect();
    let mut cut_down = |f: &Floor| -> Shape {
        let points: Vec<ShapePoint> = f.shape.points.iter().filter(|p| inside(cut, p.at, 2.0 * TOL)).cloned().collect();
        let mut lines = Vec::new();
        for l in &f.shape.lines {
            let Some((a, b)) = within(cut, l.a, l.b) else { continue };
            made.extend([(a, l.a), (b, l.b)].into_iter().filter(|(p, end)| p != end).map(|(p, _)| p));
            if a.dist(b) > TOL {
                lines.push(SplitLine { a, b, ..l.clone() });
            }
        }
        Shape { points, lines }
    };
    let (mut old, mut new) = (cut_down(was), cut_down(held));
    // The cut's corners stand as high as the ground near them, the same in both, so no cliff of contours runs round it.
    let still = |p: &&ShapePoint| !moved.iter().any(|q| q.dist(p.at) <= TOL);
    let near = |at: P2| old.points.iter().filter(still).min_by(|a, b| a.at.dist(at).total_cmp(&b.at.dist(at))).map(|p| p.z);
    let rims: Vec<ShapePoint> = made.iter().filter_map(|&at| Some(ShapePoint { at, z: near(at)?, ..Default::default() })).collect();
    if rims.len() != made.len() {
        return None;
    }
    old.points.extend(rims.iter().cloned());
    new.points.extend(rims);

    // Each triangle that differs, and each beside one, is a triangle of the whole: between corners of its own, and round no
    // other point of it.
    let drawn = |s: &Shape| -> Option<Vec<[P2; 3]>> {
        let points: Vec<P2> = s.points.iter().map(|p| p.at).collect();
        let lines: Vec<(P2, P2)> = s.lines.iter().map(|l| (l.a, l.b)).collect();
        let t = crate::triangulation::constrained(&boundary, &openings, &points, &lines).ok()?;
        t.triangles.iter().map(|k| Some([*t.points.get(k[0])?, *t.points.get(k[1])?, *t.points.get(k[2])?])).collect()
    };
    let (before, after) = (drawn(&old)?, drawn(&new)?);
    let bits = |t: &[P2; 3]| t.map(|p| (p.0.to_bits(), p.1.to_bits()));
    let had: HashSet<_> = before.iter().map(bits).collect();
    let has: HashSet<_> = after.iter().map(bits).collect();
    let at_moved = |t: &[P2; 3]| t.iter().any(|p| moved.iter().any(|q| q.dist(*p) <= TOL));
    let (mut far, mut differ) = (Vec::new(), Vec::new());
    for (tris, others) in [(&before, &has), (&after, &had)] {
        let differs = |t: &[P2; 3]| at_moved(t) || !others.contains(&bits(t));
        let at: HashSet<(u64, u64)> = tris.iter().filter(|t| differs(t)).flat_map(bits).collect();
        for t in tris.iter().filter(|t| bits(t).iter().filter(|c| at.contains(c)).count() >= 2) {
            if t.iter().any(|p| made.iter().any(|q| q.dist(*p) <= TOL)) {
                return None;
            }
            differ.push(*t);
            let (c, r) = round(t)?;
            let slack = r * 1e-9 + 2.0 * TOL;
            if !(c.0 - r > lo.0 + slack && c.1 - r > lo.1 + slack && c.0 + r < hi.0 - slack && c.1 + r < hi.1 - slack) {
                far.push((c, r + slack));
            }
        }
    }
    if !far.is_empty() {
        // Past the outline a circle may reach as far as it likes, where no point is.
        let reach = far
            .iter()
            .fold((lo, hi), |(lo, hi), (c, r)| (P2(lo.0.min(c.0 - r), lo.1.min(c.1 - r)), P2(hi.0.max(c.0 + r), hi.1.max(c.1 + r))));
        let ends = held.shape.lines.iter().flat_map(|l| [&l.a, &l.b]);
        let rings = held.boundary.iter().chain(held.openings.iter().flatten());
        let mut others = held.shape.points.iter().map(|p| &p.at).chain(ends).chain(rings);
        if others.any(|p| !inside(cut, *p, 2.0 * TOL) && inside(reach, *p, 0.0) && far.iter().any(|(c, r)| c.dist(*p) < *r)) {
            return None;
        }
    }
    let of = |shape: Shape| Floor {
        type_name: held.type_name.clone(),
        level: held.level,
        boundary: boundary.clone(),
        openings: openings.clone(),
        offset: held.offset,
        slope: 0.0,
        arrow: None,
        shape,
        structural: held.structural,
        exterior: held.exterior,
        pattern_origin: held.pattern_origin,
        pattern_angle: held.pattern_angle,
        pattern_lock: None,
        sketch: Vec::new(),
        framing: None,
        framing_angle: None,
        framing_edits: Vec::new(),
        params: Default::default(),
        joined_by: Vec::new(),
        void_cuts: Vec::new(),
        shaft_exclusions: Vec::new(),
        compositions: held.compositions.clone(),
        imported: None,
        hardscape: None,
    };
    Some(Patch { was: of(old), held: of(new), differ })
}

/// The part of a–b in box `cut`; an end within it stays the end it is.
fn within((lo, hi): Box2, a: P2, b: P2) -> Option<(P2, P2)> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    let d = b - a;
    for (p, q) in [(-d.0, a.0 - lo.0), (d.0, hi.0 - a.0), (-d.1, a.1 - lo.1), (d.1, hi.1 - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            from = from.max(q / p);
        } else {
            to = to.min(q / p);
        }
    }
    (from <= to).then(|| (if from > 0.0 { a + d * from } else { a }, if to < 1.0 { a + d * to } else { b }))
}

/// The circle through a triangle's corners: its middle and how far they are from it.
fn round([a, b, c]: &[P2; 3]) -> Option<(P2, f64)> {
    let (b, c) = (*b - *a, *c - *a);
    let d = 2.0 * (b.0 * c.1 - b.1 * c.0);
    let (bb, cc) = (b.0 * b.0 + b.1 * b.1, c.0 * c.0 + c.1 * c.1);
    let to = P2((c.1 * bb - b.1 * cc) / d, (b.0 * cc - c.0 * bb) / d);
    to.is_finite().then(|| (*a + to, to.0.hypot(to.1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    /// A survey of `n` points over a square, on a grid where `even`, with a hole, split lines, two sub-divisions and an edge
    /// that is not straight.
    fn ground(n: usize, even: bool) -> (Session, Id) {
        let mut s = Session::new();
        let mut rng = crate::site::scatter::Rng::new(3);
        let side = (n as f64).sqrt().ceil() as usize;
        let step = 1000.0;
        let far = side as f64 * step;
        let hole = |x: f64, y: f64| (x - 0.7 * far).abs() < 2500.0 && (y - 0.3 * far).abs() < 2500.0;
        let mut points = Vec::new();
        for i in 0..side {
            for j in 0..side {
                let mut nudge = || if even { 500.0 } else { 100.0 + 800.0 * rng.unit() };
                let (x, y) = ((i as f64 * step + nudge()).round(), (j as f64 * step + nudge()).round());
                if !hole(x, y) && x + y > 6000.0 {
                    let z = if even && i < side / 3 { 0.0 } else { (1200.0 * (x / 9000.0).sin() + 700.0 * (y / 6000.0).cos()).round() };
                    points.push(json!([x, y, z]));
                }
            }
        }
        let made = s.execute(
            "toposolid",
            &json!({"boundary": [[5000, 0], [far, 0], [far, far], [0, far], [0, 5000]], "points": points, "interval": 250}),
        );
        let id = made.unwrap()["id"].as_u64().unwrap();
        let (x, y) = (0.7 * far, 0.3 * far);
        if let Some(Element::Toposolid(t)) = std::sync::Arc::make_mut(&mut s.model).elements.get_mut(id) {
            t.openings =
                vec![vec![P2(x - 2000.0, y - 2000.0), P2(x + 2000.0, y - 2000.0), P2(x + 2000.0, y + 2000.0), P2(x - 2000.0, y + 2000.0)]];
            let at = |k: usize| t.shape.points[k].at;
            let ends = [(at(side * 10 + 5), at(side * 12 + 7)), (at(side * 15 + 3), at(side * 15 + 9))];
            t.shape.lines = ends.iter().map(|&(a, b)| SplitLine { a, b, ..Default::default() }).collect();
        }
        for p in
            [json!([[8000, 9000], [15000, 9500], [12000, 16000]]), json!([[20000, 20000], [26000, 20000], [26000, 25000], [20000, 25000]])]
        {
            s.execute("subdivide", &json!({"id": id, "boundary": p, "offset": 100})).unwrap();
        }
        (s, id)
    }

    #[test]
    fn what_a_drag_changes_is_found_round_it_as_on_the_whole_ground() {
        for even in [false, true] {
            let (s, id) = ground(2500, even);
            let m = &s.model;
            let was = m.shapeable(id).unwrap();
            assert!(was.shape.points.len() > FEWEST && !was.openings.is_empty() && was.shape.lines.len() == 2);
            m.shape_planes(&was).unwrap();
            let creases = m.shape_creases(&was);
            let contours = contour_lines(m, id, &was);
            let mut rng = crate::site::scatter::Rng::new(17);
            let mut pick = |n: usize| ((rng.unit() * n as f64) as usize).min(n - 1);
            let (mut round_it, mut some) = (0, 0);
            const MOVES: usize = 120;
            for k in 0..MOVES {
                let mut held = was.clone();
                let n = held.shape.points.len();
                let i = pick(n);
                let from = held.shape.points[i].at;
                match k % 3 {
                    0 => held.shape.points[i].z += 37.0 + pick(900) as f64,
                    1 => held.shape.points[i].at = P2(from.0 + pick(5000) as f64 - 2500.0, from.1 + pick(5000) as f64 - 2500.0),
                    // An edge: two at once.
                    _ => {
                        held.shape.points[i].z += 200.0;
                        held.shape.points[(i + 1) % n].z += 200.0;
                    }
                }
                let to = held.shape.points[i].at;
                for l in &mut held.shape.lines {
                    if l.a == from {
                        l.a = to
                    }
                    if l.b == from {
                        l.b = to
                    }
                }
                // Off the ground, or over a line: nothing it could be.
                if m.shape_planes(&held).is_err() {
                    continue;
                }
                let every =
                    Change { creases: fresh(&creases, m.shape_creases(&held)), contours: fresh(&contours, contour_lines(m, id, &held)) };
                let Some(patch) = around(&was, &held) else { continue };
                round_it += 1;
                let near = patch.change(m, id);
                let taken = patch.held.shape.points.len();
                assert!(taken < n / 3, "{taken} points of {n}");
                let named = |lines: &[[P3; 2]]| {
                    let key = |p: P3| p.map(|v| (v * 100.0).round() as i64);
                    let mut all: Vec<_> = lines.iter().map(|[a, b]| (key(*a).min(key(*b)), key(*a).max(key(*b)))).collect();
                    all.sort_unstable();
                    all
                };
                // A level stretch a raised point leaves touching itself at a corner stays in its triangles all over
                // ([`crate::triangulation::merge`]): the edges across it, which bend nothing, are all the whole has besides.
                let (some_lines, all_lines) = (named(&near.creases), named(&every.creases));
                let level = |(a, b): &([i64; 3], [i64; 3])| even && a[2] == 0 && b[2] == 0;
                let besides: Vec<_> = all_lines.iter().filter(|l| some_lines.binary_search(l).is_err() && !level(l)).collect();
                let not_there: Vec<_> = some_lines.iter().filter(|l| all_lines.binary_search(l).is_err()).collect();
                assert!(
                    besides.is_empty() && not_there.is_empty(),
                    "even {even}, move {k} of {from:?} to {to:?}: creases missed {besides:?}, creases not there {not_there:?}"
                );
                assert_eq!(named(&near.contours), named(&every.contours), "even {even}, move {k} of {from:?} to {to:?}: contours");
                some += usize::from(!every.creases.is_empty());
            }
            println!("even {even}: {round_it} of {MOVES} round the point, {some} with creases");
            assert!(round_it > MOVES / 2 && some > MOVES / 3, "{round_it} round the point, {some} with creases, of {MOVES}");
        }
    }

    /// A ground previewed as a drag would leave it is no longer the one the model holds: its sub-divisions are still its own,
    /// and no contour of the ground runs through them.
    #[test]
    fn a_ground_previewed_keeps_its_sub_divisions_out_of_its_contours() {
        let (s, id) = ground(900, false);
        let m = &s.model;
        let was = m.shapeable(id).unwrap();
        let mut held = was.clone();
        let far = held.shape.points.len() - 1;
        held.shape.points[far].z += 300.0;
        let whole = || Whole { lines: m.shape_creases(&was), contours: contour_lines(m, id, &was) };
        let to = held.shape.points[far].at;
        let change = change(m, id, &was, &held, whole);
        assert!(!change.contours.is_empty());
        for [a, b] in &change.contours {
            let middle = P2((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
            assert!(middle.dist(to) < 5000.0, "a contour changed at {middle:?}, the point moved at {to:?}");
        }
    }
}
