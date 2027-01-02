//! Solids cut from solids, for a family's voids: convex polygons in binary space partitions, as
//! csg.js does it. A tree is built and walked with a worklist rather than by recursion (a smooth
//! surface of many faces makes a tree as deep as it has faces), and everything done is counted
//! against a [`Meter`], so a hostile shape ends in an error, not a hang.

use crate::view3d::{P3, add, cross, dot, mul, sub};

/// Triangles either solid may have.
pub const MAX_TRIANGLES: usize = 20_000;
/// How near a plane, mm, a point lies on it.
pub(crate) const EPS: f64 = 1e-5;
/// A triangle with less area than this, mm², has no plane worth cutting by.
const SLIVER: f64 = 1e-6;

/// What cutting may cost: corners checked against planes, and polygons split in two.
#[derive(Debug)]
pub struct Meter {
    work: u64,
    splits: u64,
}

impl Default for Meter {
    fn default() -> Meter {
        Meter { work: 40_000_000, splits: 400_000 }
    }
}

pub(crate) const TOO_MUCH: &str = "it has too many faces to cut: give it fewer sides, or fewer triangles";

impl Meter {
    #[cfg(test)]
    pub(crate) fn poor(work: u64) -> Meter {
        Meter { work, ..Meter::default() }
    }

    #[cfg(test)]
    pub(crate) fn left(&self) -> u64 {
        self.work
    }

    /// Spend from both the current family's budget and a budget shared by cuts throughout its nested tree.
    pub(crate) fn together<T>(&mut self, shared: &mut Self, run: impl FnOnce(&mut Self) -> T) -> T {
        let work = self.work.min(shared.work);
        let splits = self.splits.min(shared.splits);
        let mut available = Self { work, splits };
        let result = run(&mut available);
        let spent = work - available.work;
        let split = splits - available.splits;
        self.work -= spent;
        shared.work -= spent;
        self.splits -= split;
        shared.splits -= split;
        result
    }

    fn work(&mut self, corners: usize) -> Result<(), String> {
        self.work = self.work.checked_sub(corners as u64 + 1).ok_or(TOO_MUCH)?;
        Ok(())
    }

    fn split(&mut self) -> Result<(), String> {
        self.splits = self.splits.checked_sub(1).ok_or(TOO_MUCH)?;
        Ok(())
    }

    /// Count work outside the cutter against the same budget as the cuts it prepares.
    pub(crate) fn spend(&mut self, steps: usize) -> Result<(), String> {
        self.work = self.work.checked_sub(steps as u64).ok_or(TOO_MUCH)?;
        Ok(())
    }
}

/// A convex polygon, its corners counter-clockwise seen from where its normal `n` points, in the
/// plane of the points `p` where `n · p = w`; `tag`, the face of the triangle it was cut from, which its parts keep.
#[derive(Clone)]
struct Poly {
    v: Vec<P3>,
    n: P3,
    w: f64,
    tag: u32,
}

impl Poly {
    /// A triangle as a polygon; none for one too small to have a plane.
    fn of(t: &[P3; 3], tag: u32) -> Option<Poly> {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = dot(n, n).sqrt();
        (len > 2.0 * SLIVER).then(|| {
            let n = mul(n, 1.0 / len);
            Poly { v: t.to_vec(), n, w: dot(n, t[0]), tag }
        })
    }

    fn area(&self) -> f64 {
        let first = self.v.first().copied().unwrap_or_default();
        let twice = self.v.windows(2).skip(1).map(|w| dot(self.n, cross(sub(w[0], first), sub(w[1], first)))).sum::<f64>();
        twice.abs() / 2.0
    }

    fn flip(&mut self) {
        self.v.reverse();
        self.n = mul(self.n, -1.0);
        self.w = -self.w;
    }

    /// Its triangles, fanned from its first corner; those with no area left out.
    fn triangles(&self) -> impl Iterator<Item = [P3; 3]> + '_ {
        let first = self.v.first().copied().unwrap_or_default();
        self.v.windows(2).skip(1).map(move |w| [first, w[0], w[1]]).filter(|[a, b, c]| {
            let n = cross(sub(*b, *a), sub(*c, *a));
            dot(n, n) > (2.0 * SLIVER).powi(2)
        })
    }
}

/// What a plane makes of a polygon.
enum Side {
    /// All of it in the plane, its normal the same way as the plane's (true) or the other.
    On(Poly, bool),
    Front(Poly),
    Back(Poly),
    /// Across it: the part in front and the part behind, either too small to hold gone.
    Across(Option<Poly>, Option<Poly>),
}

/// `p` against the plane `n · x = w`.
fn divide(n: P3, w: f64, p: Poly) -> Side {
    let kinds: Vec<i8> =
        p.v.iter()
            .map(|c| {
                let d = dot(n, *c) - w;
                if d > EPS {
                    1
                } else if d < -EPS {
                    -1
                } else {
                    0
                }
            })
            .collect();
    match (kinds.contains(&1), kinds.contains(&-1)) {
        (false, false) => {
            let same = dot(n, p.n) > 0.0;
            Side::On(p, same)
        }
        (true, false) => Side::Front(p),
        (false, true) => Side::Back(p),
        (true, true) => {
            let (mut front, mut back) = (Vec::new(), Vec::new());
            let m = p.v.len();
            for i in 0..m {
                let (Some(&a), Some(&b), Some(&ka), Some(&kb)) = (p.v.get(i), p.v.get((i + 1) % m), kinds.get(i), kinds.get((i + 1) % m))
                else {
                    continue;
                };
                if ka != -1 {
                    front.push(a);
                }
                if ka != 1 {
                    back.push(a);
                }
                // One corner in front and the next behind: the edge between them crosses the plane.
                if ka * kb == -1 {
                    let c = add(a, mul(sub(b, a), (w - dot(n, a)) / dot(n, sub(b, a))));
                    front.push(c);
                    back.push(c);
                }
            }
            let part = |v: Vec<P3>| (v.len() >= 3).then_some(Poly { v, n: p.n, w: p.w, tag: p.tag });
            Side::Across(part(front), part(back))
        }
    }
}

struct Node {
    n: P3,
    w: f64,
    /// The polygons lying in its plane.
    polys: Vec<Poly>,
    front: Option<usize>,
    back: Option<usize>,
}

/// A solid's surface as a tree of planes, in front of each what's outside it, behind what's in.
struct Bsp {
    nodes: Vec<Node>,
}

impl Bsp {
    fn of(tris: &[[P3; 3]], tags: &[u32], meter: &mut Meter) -> Result<Bsp, String> {
        let mut bsp = Bsp { nodes: Vec::new() };
        let tag = |i: usize| tags.get(i).copied().unwrap_or_default();
        bsp.build(tris.iter().enumerate().filter_map(|(i, t)| Poly::of(t, tag(i))).collect(), meter)?;
        Ok(bsp)
    }

    fn node(first: &Poly) -> Node {
        Node { n: first.n, w: first.w, polys: Vec::new(), front: None, back: None }
    }

    /// `polys` added to the tree: each goes down it as far as the node whose plane it lies in, and
    /// a node is made, on the first polygon there, where it runs off the tree.
    fn build(&mut self, polys: Vec<Poly>, meter: &mut Meter) -> Result<(), String> {
        let Some(first) = polys.first() else { return Ok(()) };
        if self.nodes.is_empty() {
            self.nodes.push(Bsp::node(first));
        }
        let mut stack = vec![(0, polys)];
        while let Some((i, polys)) = stack.pop() {
            let Some((n, w)) = self.nodes.get(i).map(|x| (x.n, x.w)) else { continue };
            let (mut here, mut front, mut back) = (Vec::new(), Vec::new(), Vec::new());
            for p in polys {
                meter.work(p.v.len())?;
                match divide(n, w, p) {
                    Side::On(p, _) => here.push(p),
                    Side::Front(p) => front.push(p),
                    Side::Back(p) => back.push(p),
                    Side::Across(f, b) => {
                        meter.split()?;
                        front.extend(f);
                        back.extend(b);
                    }
                }
            }
            if let Some(node) = self.nodes.get_mut(i) {
                node.polys.extend(here);
            }
            for (list, ahead) in [(front, true), (back, false)] {
                let Some(first) = list.first() else { continue };
                let known = self.nodes.get(i).and_then(|x| if ahead { x.front } else { x.back });
                let child = known.unwrap_or_else(|| {
                    let c = self.nodes.len();
                    self.nodes.push(Bsp::node(first));
                    c
                });
                if let Some(node) = self.nodes.get_mut(i) {
                    *(if ahead { &mut node.front } else { &mut node.back }) = Some(child);
                }
                stack.push((child, list));
            }
        }
        Ok(())
    }

    /// The parts of `polys` outside the solid: what ends in front of a leaf stays, what ends behind one is in it.
    fn clip(&self, polys: Vec<Poly>, meter: &mut Meter) -> Result<Vec<Poly>, String> {
        if self.nodes.is_empty() {
            return Ok(polys);
        }
        let mut kept = Vec::new();
        let mut stack = vec![(0, polys)];
        while let Some((i, polys)) = stack.pop() {
            let Some(node) = self.nodes.get(i) else { continue };
            let (mut front, mut back) = (Vec::new(), Vec::new());
            for p in polys {
                meter.work(p.v.len())?;
                match divide(node.n, node.w, p) {
                    Side::On(p, true) | Side::Front(p) => front.push(p),
                    Side::On(p, false) | Side::Back(p) => back.push(p),
                    Side::Across(f, b) => {
                        meter.split()?;
                        front.extend(f);
                        back.extend(b);
                    }
                }
            }
            match node.front {
                Some(c) => stack.push((c, front)),
                None => kept.extend(front),
            }
            if let Some(c) = node.back {
                stack.push((c, back));
            }
        }
        Ok(kept)
    }

    /// Its own polygons clipped to what's outside `other`'s solid.
    fn clip_to(&mut self, other: &Bsp, meter: &mut Meter) -> Result<(), String> {
        for node in &mut self.nodes {
            node.polys = other.clip(std::mem::take(&mut node.polys), meter)?;
        }
        Ok(())
    }

    /// Inside out: what was the solid is all that isn't.
    fn invert(&mut self) {
        for node in &mut self.nodes {
            node.polys.iter_mut().for_each(Poly::flip);
            node.n = mul(node.n, -1.0);
            node.w = -node.w;
            std::mem::swap(&mut node.front, &mut node.back);
        }
    }

    fn polygons(&self) -> Vec<Poly> {
        self.nodes.iter().flat_map(|n| n.polys.iter().cloned()).collect()
    }
}

/// The corners of the box round `tris`.
pub(crate) fn bounds(tris: &[[P3; 3]]) -> (P3, P3) {
    bounds_of(tris.iter().flatten().copied())
}

pub(crate) fn bounds_of(points: impl Iterator<Item = P3>) -> (P3, P3) {
    points.fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

/// Whether the bounds are clear of each other at the cutter's precision.
pub(crate) fn bounds_miss((lo_s, hi_s): (P3, P3), (lo_v, hi_v): (P3, P3)) -> bool {
    (0..3).any(|k| lo_v[k] > hi_s[k] + EPS || hi_v[k] < lo_s[k] - EPS)
}

/// `solid` less what `void` takes of it: each a closed surface of triangles turned outward; what's
/// left, as triangles, none if the void swallows it. A void away from it leaves it as it was.
pub fn subtract(solid: &[[P3; 3]], void: &[[P3; 3]], meter: &mut Meter) -> Result<Vec<[P3; 3]>, String> {
    subtract_tagged(solid, &[], void, &[], meter).map(|(tris, _)| tris)
}

/// [`subtract`], each triangle tagged (the face of its form it is): `solid`'s and `void`'s each by its tag in `solid_tags`
/// and `void_tags` (one it lacks, 0), and what is left by the tag of the triangle it was cut from, one per triangle. The
/// triangles are [`subtract`]'s, bit for bit.
pub fn subtract_tagged(
    solid: &[[P3; 3]],
    solid_tags: &[u32],
    void: &[[P3; 3]],
    void_tags: &[u32],
    meter: &mut Meter,
) -> Result<(Vec<[P3; 3]>, Vec<u32>), String> {
    for (what, n) in [("the form cut", solid.len()), ("the void", void.len())] {
        if n > MAX_TRIANGLES {
            return Err(format!("{what} has {n} triangles; it can't have more than {MAX_TRIANGLES} to cut"));
        }
    }
    if bounds_miss(bounds(solid), bounds(void)) {
        return Ok((solid.to_vec(), (0..solid.len()).map(|i| solid_tags.get(i).copied().unwrap_or_default()).collect()));
    }
    let (mut a, mut b) = (Bsp::of(solid, solid_tags, meter)?, Bsp::of(void, void_tags, meter)?);
    a.invert();
    a.clip_to(&b, meter)?;
    b.clip_to(&a, meter)?;
    b.invert();
    b.clip_to(&a, meter)?;
    b.invert();
    a.build(b.polygons(), meter)?;
    a.invert();
    Ok(a.polygons().iter().flat_map(|p| p.triangles().map(move |t| (t, p.tag))).unzip())
}

/// The part of a face inside a box. The box is only a window on the surface, never a new face.
fn in_box(mut p: Poly, (lo, hi): (P3, P3), meter: &mut Meter) -> Result<Option<Poly>, String> {
    for (k, (low, high)) in lo.iter().zip(&hi).enumerate() {
        for (sign, at) in [(1.0, *high), (-1.0, -*low)] {
            let n: P3 = std::array::from_fn(|c| if c == k { sign } else { 0.0 });
            meter.work(p.v.len())?;
            p = match divide(n, at, p) {
                Side::On(q, _) | Side::Back(q) | Side::Across(_, Some(q)) => q,
                Side::Front(_) | Side::Across(_, None) => return Ok(None),
            };
        }
    }
    Ok(Some(p))
}

/// [`subtract_tagged`] for a solid that many voids are cut out of one after the other, each in its own place: what is away
/// from `void` isn't looked at, and a face `void` takes nothing of stays the one triangle it was, so what a cut costs, and
/// leaves behind, is what is near it. It fills what [`subtract`]'s does, in other triangles.
pub(crate) fn subtract_near(
    solid: &[[P3; 3]],
    solid_tags: &[u32],
    void: &[[P3; 3]],
    void_tags: &[u32],
    meter: &mut Meter,
) -> Result<(Vec<[P3; 3]>, Vec<u32>), String> {
    if solid.len().max(void.len()) > MAX_TRIANGLES * 5 || void.len() > MAX_TRIANGLES {
        return Err(TOO_MUCH.to_string());
    }
    let tag = |tags: &[u32], i: usize| tags.get(i).copied().unwrap_or_default();
    let (lo, hi) = bounds(void);
    // A little more than the void, so that a face flush with one of its own is wholly in it.
    let (lo, hi): (P3, P3) = (lo.map(|v| v - 1.0), hi.map(|v| v + 1.0));
    let mut kept: Vec<([P3; 3], u32)> = Vec::with_capacity(solid.len());
    let mut near: Vec<Poly> = Vec::new();
    for (i, t) in solid.iter().enumerate() {
        meter.work(3)?;
        match Poly::of(t, tag(solid_tags, i)).filter(|_| !bounds_miss(bounds(std::slice::from_ref(t)), (lo, hi))) {
            Some(p) => near.push(p),
            None => kept.push((*t, tag(solid_tags, i))),
        }
    }
    let cutter = Bsp::of(void, void_tags, meter)?;
    // The solid as it is in that box: of its surface there alone, the tree says of every point of the box whether it is in it.
    let mut local: Vec<Poly> = Vec::new();
    for p in &near {
        local.extend(in_box(p.clone(), (lo, hi), meter)?);
    }
    if local.is_empty() {
        // None of its surface is there: the void is all in it, a hollow, or all out of it.
        let middle = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
        if holds(solid, middle) {
            kept.extend(void.iter().enumerate().map(|(i, [a, b, c])| ([*a, *c, *b], tag(void_tags, i))));
        }
        kept.extend(near.iter().flat_map(|p| p.triangles().map(|t| (t, p.tag))));
        return Ok(kept.into_iter().unzip());
    }
    // Its surface outside the void: turned, so that a face flush with the void's goes and one that only touches it stays.
    for p in near {
        let mut turned = p.clone();
        turned.flip();
        let whole = turned.area();
        let left = cutter.clip(vec![turned], meter)?;
        if left.iter().map(Poly::area).sum::<f64>() >= whole - SLIVER {
            kept.extend(p.triangles().map(|t| (t, p.tag)));
            continue;
        }
        for mut q in left {
            q.flip();
            kept.extend(q.triangles().map(|t| (t, q.tag)));
        }
    }
    // And the void's inside it, turned to face the hole; none that lies in a face of the solid.
    let mut inside = Bsp { nodes: Vec::new() };
    inside.build(local, meter)?;
    inside.invert();
    for p in void.iter().enumerate().filter_map(|(i, t)| Poly::of(t, tag(void_tags, i))) {
        let whole = p.area();
        let mut turned = p.clone();
        turned.flip();
        let mut left = inside.clip(vec![p], meter)?;
        left.iter_mut().for_each(Poly::flip);
        let left = inside.clip(left, meter)?;
        if left.iter().map(Poly::area).sum::<f64>() >= whole - SLIVER {
            kept.extend(turned.triangles().map(|t| (t, turned.tag)));
        } else {
            kept.extend(left.iter().flat_map(|q| q.triangles().map(|t| (t, q.tag))));
        }
    }
    Ok(kept.into_iter().unzip())
}

/// Whether point `p`, on no face of it, is in closed surface `tris`: how many times it turns round the point.
fn holds(tris: &[[P3; 3]], p: P3) -> bool {
    let turns: f64 = tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|q| sub(q, p));
            let (la, lb, lc) = (dot(a, a).sqrt(), dot(b, b).sqrt(), dot(c, c).sqrt());
            let down = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
            2.0 * dot(a, cross(b, c)).atan2(down)
        })
        .sum();
    turns.abs() > 2.0 * std::f64::consts::PI
}

/// The volume either of two closed, outward-facing meshes fills, as one surface: what they share counted once. Two apart
/// are both, as they are.
pub fn union(a: &[[P3; 3]], b: &[[P3; 3]], meter: &mut Meter) -> Result<Vec<[P3; 3]>, String> {
    for (what, n) in [("the first solid", a.len()), ("the second solid", b.len())] {
        if n > MAX_TRIANGLES {
            return Err(format!("{what} has {n} triangles; it can't have more than {MAX_TRIANGLES} to join"));
        }
    }
    let ((lo_a, hi_a), (lo_b, hi_b)) = (bounds(a), bounds(b));
    if (0..3).any(|k| lo_b[k] > hi_a[k] + EPS || hi_b[k] < lo_a[k] - EPS) {
        return Ok(a.iter().chain(b).copied().collect());
    }
    let (mut a, mut b) = (Bsp::of(a, &[], meter)?, Bsp::of(b, &[], meter)?);
    a.clip_to(&b, meter)?;
    b.clip_to(&a, meter)?;
    b.invert();
    b.clip_to(&a, meter)?;
    b.invert();
    a.build(b.polygons(), meter)?;
    Ok(a.polygons().iter().flat_map(Poly::triangles).collect())
}

/// The common volume of two closed, outward-facing meshes, as a surface. Coordinates are translated
/// close to the origin by the caller for stable plane arithmetic.
pub(crate) fn intersect(a: &[[P3; 3]], b: &[[P3; 3]], meter: &mut Meter) -> Result<Vec<[P3; 3]>, String> {
    if a.len().max(b.len()) > MAX_TRIANGLES {
        return Err(TOO_MUCH.to_string());
    }
    common(Bsp::of(a, &[], meter)?, Bsp::of(b, &[], meter)?, meter)
}

/// Retry a clash whose cut escaped the solids' common bounds. A tight return in a sweep can fold
/// over itself far from the other solid. As in `subtract_near`, only faces inside the window can
/// separate points in it. Keep a little more so no edge of the window belongs to the answer.
pub(crate) fn intersect_near(a: &[[P3; 3]], b: &[[P3; 3]], (lo, hi): (P3, P3), meter: &mut Meter) -> Result<Vec<[P3; 3]>, String> {
    if a.len().max(b.len()) > MAX_TRIANGLES {
        return Err(TOO_MUCH.to_string());
    }
    let window = (lo.map(|n| n - 1.0), hi.map(|n| n + 1.0));
    let local = |tris: &[[P3; 3]], meter: &mut Meter| -> Result<Bsp, String> {
        let mut faces = Vec::new();
        for t in tris {
            meter.work(3)?;
            if !bounds_miss(bounds(std::slice::from_ref(t)), window)
                && let Some(p) = Poly::of(t, 0)
            {
                faces.extend(in_box(p, window, meter)?);
            }
        }
        let mut tree = Bsp { nodes: Vec::new() };
        tree.build(faces, meter)?;
        Ok(tree)
    };
    // With no boundary in the window the entire overlap is either inside that solid or outside it.
    let middle = mul(add(lo, hi), 0.5);
    let left = local(a, meter)?;
    if left.nodes.is_empty() {
        return Ok(if holds(a, middle) { b.to_vec() } else { Vec::new() });
    }
    let right = local(b, meter)?;
    if right.nodes.is_empty() {
        return Ok(if holds(b, middle) { a.to_vec() } else { Vec::new() });
    }
    common(left, right, meter)
}

fn common(mut a: Bsp, mut b: Bsp, meter: &mut Meter) -> Result<Vec<[P3; 3]>, String> {
    a.invert();
    b.clip_to(&a, meter)?;
    b.invert();
    a.clip_to(&b, meter)?;
    b.clip_to(&a, meter)?;
    a.build(b.polygons(), meter)?;
    a.invert();
    Ok(a.polygons().iter().flat_map(Poly::triangles).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `lo` to `hi`, its faces turned out.
    fn cuboid(lo: P3, hi: P3) -> Vec<[P3; 3]> {
        let v = |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
        [
            [v(0, 0, 1), v(1, 0, 1), v(1, 1, 1), v(0, 1, 1)],
            [v(0, 0, 0), v(0, 1, 0), v(1, 1, 0), v(1, 0, 0)],
            [v(0, 0, 0), v(1, 0, 0), v(1, 0, 1), v(0, 0, 1)],
            [v(1, 1, 0), v(0, 1, 0), v(0, 1, 1), v(1, 1, 1)],
            [v(0, 1, 0), v(0, 0, 0), v(0, 0, 1), v(0, 1, 1)],
            [v(1, 0, 0), v(1, 1, 0), v(1, 1, 1), v(1, 0, 1)],
        ]
        .iter()
        .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
        .collect()
    }

    /// A closed surface's volume: the signed tetrahedra from the origin, positive while it faces out.
    fn volume(tris: &[[P3; 3]]) -> f64 {
        tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
    }

    /// The surface's area.
    fn area(tris: &[[P3; 3]]) -> f64 {
        tris.iter()
            .map(|[a, b, c]| {
                let n = cross(sub(*b, *a), sub(*c, *a));
                dot(n, n).sqrt() / 2.0
            })
            .sum()
    }

    fn cut(solid: &[[P3; 3]], void: &[[P3; 3]]) -> Vec<[P3; 3]> {
        subtract(solid, void, &mut Meter::default()).unwrap()
    }

    #[test]
    fn a_void_takes_its_volume_from_the_solid_wherever_it_lies() {
        let slab = cuboid([0.0, 0.0, 0.0], [1000.0, 1000.0, 100.0]);
        // The volume left, and the surface it has, of a slab less a box: through it; flush with its top, as a pocket;
        // at a corner, flush with three of its faces; across a whole side, flush with its top, bottom and front; inside
        // it, a cavity; round it all, nothing.
        for (what, lo, hi, left, surface) in [
            ("through", [400.0, 400.0, -10.0], [600.0, 600.0, 110.0], 1e8 - 4e6, 2.4e6),
            ("a pocket", [400.0, 400.0, 50.0], [600.0, 600.0, 100.0], 1e8 - 2e6, 2.44e6),
            ("a corner", [0.0, 0.0, 0.0], [500.0, 500.0, 50.0], 1e8 - 1.25e7, 2.4e6),
            ("a side", [-10.0, 0.0, 0.0], [1010.0, 300.0, 100.0], 1e8 - 3e7, 1.74e6),
            ("a cavity", [400.0, 400.0, 40.0], [600.0, 600.0, 60.0], 1e8 - 8e5, 2.496e6),
            ("all of it", [-1.0, -1.0, -1.0], [1001.0, 1001.0, 101.0], 0.0, 0.0),
        ] {
            let got = cut(&slab, &cuboid(lo, hi));
            assert!((volume(&got) - left).abs() < 1e-3, "{what}: {} left, not {left}", volume(&got));
            assert!((area(&got) - surface).abs() < 1e-3, "{what}: {} of surface, not {surface}", area(&got));
        }
    }

    #[test]
    fn a_union_counts_what_two_solids_share_once() {
        let a = cuboid([0.0; 3], [100.0; 3]);
        let join = |b: &[[P3; 3]]| union(&a, b, &mut Meter::default()).unwrap();
        // Overlapping by half, side by side, apart, and one inside the other.
        for (what, lo, hi, both) in [
            ("overlapping", [50.0, 0.0, 0.0], [150.0, 100.0, 100.0], 1.5e6),
            ("touching", [100.0, 0.0, 0.0], [200.0, 100.0, 100.0], 2e6),
            ("apart", [300.0, 0.0, 0.0], [400.0, 100.0, 100.0], 2e6),
            ("inside", [10.0, 10.0, 10.0], [20.0, 20.0, 20.0], 1e6),
        ] {
            let got = join(&cuboid(lo, hi));
            assert!((volume(&got) - both).abs() < 1e-3, "{what}: {} not {both}", volume(&got));
        }
    }

    #[test]
    fn a_solid_cut_by_itself_is_nothing_and_by_what_is_away_is_as_it_was() {
        let a = cuboid([0.0; 3], [100.0; 3]);
        assert!(cut(&a, &a).is_empty());
        let away = cuboid([500.0; 3], [600.0; 3]);
        assert_eq!(cut(&a, &away), a);
        // Less a box touching it only along a face, it keeps all it has.
        let beside = cuboid([100.0, 0.0, 0.0], [200.0, 100.0, 100.0]);
        assert!((volume(&cut(&a, &beside)) - 1e6).abs() < 1e-3);
    }

    #[test]
    fn a_cut_by_many_faces_runs_on_a_small_stack_and_a_hostile_one_is_refused() {
        // A tube's 512 faces make a tree 512 deep.
        let ring = |z: f64, k: usize, n: usize| {
            let (s, c) = (k as f64 * std::f64::consts::TAU / n as f64).sin_cos();
            [200.0 * c, 200.0 * s, z]
        };
        let n = 256;
        let tube: Vec<[P3; 3]> = (0..n)
            .flat_map(|k| {
                let (a, b, c, d) = (ring(0.0, k, n), ring(0.0, k + 1, n), ring(500.0, k, n), ring(500.0, k + 1, n));
                [[a, b, d], [a, d, c], [[0.0, 0.0, 500.0], c, d], [[0.0, 0.0, 0.0], b, a]]
            })
            .collect();
        let half = cuboid([-1000.0, -1000.0, -10.0], [1000.0, 0.0, 510.0]);
        let (tube2, half2) = (tube.clone(), half.clone());
        let got = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || cut(&tube2, &half2)).unwrap().join().unwrap();
        let whole = volume(&tube);
        assert!((volume(&got) / (whole / 2.0) - 1.0).abs() < 1e-3, "{} of {whole}", volume(&got));
        // Too many triangles, or too little budget, is said, not attempted without end.
        let many = vec![tube[0]; MAX_TRIANGLES + 1];
        assert!(subtract(&many, &half, &mut Meter::default()).unwrap_err().contains("20000"));
        let mut poor = Meter { work: 1000, splits: 1000 };
        assert!(subtract(&tube, &half, &mut poor).unwrap_err().contains("too many faces"));
        // Triangles with corners that aren't numbers, or no area, take nothing and don't crash it.
        let odd = [[[f64::NAN; 3]; 3], [[f64::INFINITY; 3]; 3], [[0.0; 3]; 3]];
        assert!(subtract(&odd, &half, &mut Meter::default()).is_ok() && subtract(&half, &odd, &mut Meter::default()).is_ok());
    }

    #[test]
    fn a_clash_cut_discards_contact_and_overlapping_boxes_without_solid_intersection() {
        let transform = |x: f64, y: f64| {
            let k = std::f64::consts::FRAC_1_SQRT_2;
            move |[a, b, z]: P3| [(a - b) * k + x, (a + b) * k + y, z]
        };
        let first = cuboid([0.0, 0.0, 0.0], [1000.0, 50.0, 50.0]);
        let cut = |a: &[[P3; 3]], b: &[[P3; 3]]| super::intersect(a, b, &mut Meter::default()).unwrap();
        let touching = cuboid([0.0, 50.0, 0.0], [1000.0, 100.0, 50.0]);
        assert!(volume(&cut(&first, &touching)).abs() < 1e-5);
        let a: Vec<_> = first.iter().map(|t| t.map(transform(0.0, 0.0))).collect();
        let b: Vec<_> = first.iter().map(|t| t.map(transform(0.0, 100.0))).collect();
        let ((lo_a, hi_a), (lo_b, hi_b)) = (bounds(&a), bounds(&b));
        assert!((0..3).all(|i| lo_a[i] < hi_b[i] && lo_b[i] < hi_a[i]));
        assert!(cut(&a, &b).is_empty());
        let contained = cuboid([100.0, 10.0, 10.0], [200.0, 20.0, 20.0]);
        assert!((volume(&cut(&first, &contained)) - 10_000.0).abs() < 1e-5);
    }

    /// A box turned `turn` radians about its middle, upright.
    fn block(c: P3, half: P3, turn: f64) -> Vec<[P3; 3]> {
        let at = |x: f64, y: f64, z: f64| {
            let (x, y) = (x * half[0], y * half[1]);
            [c[0] + x * turn.cos() - y * turn.sin(), c[1] + x * turn.sin() + y * turn.cos(), c[2] + z * half[2]]
        };
        let ring = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let mut out = Vec::new();
        for i in 0..4 {
            let ((ax, ay), (bx, by)) = (ring[i], ring[(i + 1) % 4]);
            let (a, b, c, d) = (at(ax, ay, -1.0), at(bx, by, -1.0), at(bx, by, 1.0), at(ax, ay, 1.0));
            out.extend([[a, b, c], [a, c, d]]);
        }
        let [a, b, c, d] = ring.map(|(x, y)| at(x, y, 1.0));
        out.extend([[a, b, c], [a, c, d]]);
        let [a, b, c, d] = ring.map(|(x, y)| at(x, y, -1.0));
        out.extend([[a, c, b], [a, d, c]]);
        out
    }

    #[test]
    fn a_local_clash_keeps_the_closed_intersection_in_either_order() {
        let slab = block([0.0; 3], [3000.0, 2000.0, 150.0], 0.0);
        for other in [
            block([0.0; 3], [20.0; 3], 0.4),
            block([2980.0, 0.0, 0.0], [200.0, 150.0, 1000.0], 0.32),
            block([100.0, 1940.0, 100.0], [200.0, 150.0, 50.0], 0.7),
            block([3000.0, 2000.0, 170.0], [60.0, 50.0, 40.0], 0.0),
        ] {
            let ((u, v), (x, y)) = (bounds(&slab), bounds(&other));
            let overlap = (std::array::from_fn(|i| u[i].max(x[i])), std::array::from_fn(|i| v[i].min(y[i])));
            let whole = intersect(&slab, &other, &mut Meter::default()).unwrap();
            for (a, b) in [(&slab, &other), (&other, &slab)] {
                let near = intersect_near(a, b, overlap, &mut Meter::default()).unwrap();
                assert!((volume(&near) - volume(&whole)).abs() < 0.001);
                assert!((area(&near) - area(&whole)).abs() < 0.001);
                // The oriented areas of a closed cut balance, independent of where it sits in the project.
                let net = near.iter().fold([0.0; 3], |sum, [a, b, c]| add(sum, cross(sub(*b, *a), sub(*c, *a))));
                assert!(net.iter().all(|n| n.abs() < 1e-6), "{net:?}");
                assert!(intersect_near(a, b, overlap, &mut Meter::poor(1)).is_err());
            }
        }
    }

    #[test]
    fn a_cut_near_it_fills_what_a_cut_of_the_whole_does() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut dice = |span: f64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1000) as f64 / 1000.0 * span
        };
        for n in 0..60 {
            let (mut near, mut whole) = (block([0.0; 3], [3000.0, 2000.0, 150.0], 0.0), block([0.0; 3], [3000.0, 2000.0, 150.0], 0.0));
            for k in 0..5 {
                // Through it, half in it, flush with its top or its edge, inside it whole, and away from it.
                let (x, y) = ((dice(6000.0) - 3000.0).round(), (dice(4000.0) - 2000.0).round());
                let turn = if k % 2 == 0 { dice(1.5) } else { 0.0 };
                let v = match (n + k) % 5 {
                    0 => block([x, y, 0.0], [200.0, 150.0, 1000.0], turn),
                    1 => block([x, y, 100.0], [300.0, 100.0, 50.0], turn),
                    2 => block([2900.0, y, 0.0], [100.0, 400.0, 150.0], 0.0),
                    3 => block([x / 2.0, y / 2.0, 0.0], [100.0, 100.0, 100.0], turn),
                    _ => block([x, y, 5000.0], [100.0, 100.0, 100.0], turn),
                };
                near = subtract_near(&near, &[], &v, &[], &mut Meter::default()).unwrap().0;
                whole = subtract(&whole, &v, &mut Meter::default()).unwrap();
                let (a, b) = (volume(&near), volume(&whole));
                assert!((a - b).abs() < 1.0, "{n} {k}: {a} is not {b}");
                // Closed: it fills as much from wherever it is measured.
                let moved: Vec<[P3; 3]> = near.iter().map(|t| t.map(|p| add(p, [7e4, -3e4, 5e4]))).collect();
                assert!((volume(&moved) - a).abs() < 1.0, "{n} {k}: it is open");
            }
        }
    }

    #[test]
    fn a_slab_that_two_hundred_columns_go_through_is_cut_within_what_one_cut_may_cost() {
        let mut slab = block([0.0; 3], [50_000.0, 25_000.0, 100.0], 0.0);
        let mut meter = Meter::default();
        for (x, y) in (0..20).flat_map(|x| (0..10).map(move |y| (x, y))) {
            let at = [f64::from(x) * 4800.0 - 45_600.0, f64::from(y) * 4800.0 - 21_600.0, 0.0];
            slab = subtract_near(&slab, &[], &block(at, [200.0, 200.0, 2000.0], 0.0), &[], &mut meter).unwrap().0;
        }
        let want = 1e5 * 5e4 * 200.0 - 200.0 * 400.0 * 400.0 * 200.0;
        assert!((volume(&slab) - want).abs() < 100.0, "{} is not {want}", volume(&slab));
        assert!(slab.len() < 8_000, "{} triangles", slab.len());
        println!("{} triangles, {} of the work left", slab.len(), meter.left());
    }
}
