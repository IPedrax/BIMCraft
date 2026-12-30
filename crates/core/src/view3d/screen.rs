//! What is near a pixel of a scene: the corner a picked point snaps to, the edge a dimension measures, the face in front.
//! Found among the triangles near the line of sight through it, in a hierarchy of boxes over the scene's triangles (in runs
//! of at most [`RUN`] of one element, in their order), made once for every camera when a pick first asks; not by projecting every triangle of the
//! model again at every move of the pointer. [`Scene::corner_near`], [`Scene::edge_near`] and the pick behind them ask it.

use super::{Camera, P3, Projector, Scene, gpu, render_pool};

/// How near the camera box `b` may come where the line of sight through pixel `at` meets it: its nearest corner, and
/// anything where it reaches behind the eye; none where the line misses it.
fn nearest(k: &Projector, b: (P3, P3), at: (f64, f64)) -> Option<f64> {
    nearest_within(k, b, at, 2.0)
}

/// [`nearest`] for lines of sight through pixels up to `margin` px from `at`.
fn nearest_within(k: &Projector, b: (P3, P3), at: (f64, f64), margin: f64) -> Option<f64> {
    nearest_where(k, b, at, margin).map(|(z, _)| z)
}

/// [`nearest_within`], and the rectangle of the screen the box's picture lies in (none where it reaches behind the eye).
fn nearest_where(k: &Projector, b: (P3, P3), at: (f64, f64), margin: f64) -> Option<(f64, Option<[f64; 4]>)> {
    if gpu::outside(k, b, at, margin) {
        return None;
    }
    let (mut z, mut rect) = (f64::NEG_INFINITY, [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]);
    for c in 0..8 {
        let p = [0, 1, 2].map(|a| if c >> a & 1 == 0 { b.0[a] } else { b.1[a] });
        if k.ahead(p) < super::NEAR {
            return Some((f64::INFINITY, None));
        }
        let (x, y, d) = k.at(p);
        z = z.max(d);
        rect = [rect[0].min(x), rect[1].min(y), rect[2].max(x), rect[3].max(y)];
    }
    Some((z, Some(rect)))
}

/// A side of a triangle by its corners to a micron, the lesser first, as [`Scene::edges`] names it.
type Side = ([i64; 3], [i64; 3]);

/// The most triangles in a row the hierarchy holds as one: those of one element, which lie together.
const RUN: usize = 16;

/// The hierarchy over a scene's runs of triangles, and where each run starts (and the last ends) in `order`: the scene's
/// triangles, each element's together, those of one of many triangles by where they lie ([`by_place`]).
pub(crate) struct Near {
    bvh: gpu::Bvh,
    starts: Vec<u32>,
    order: Vec<u32>,
}

impl Near {
    fn run(&self, r: usize) -> impl Iterator<Item = usize> + '_ {
        let at = |k: usize| self.starts.get(k).map_or(0, |s| *s as usize);
        self.order.get(at(r)..at(r + 1).max(at(r))).unwrap_or_default().iter().map(|i| *i as usize)
    }
}

/// Puts `among`, triangles of one element, in order of where they lie, along a curve that keeps near what is near: a
/// survey's come in the order its points were read, and sixteen in a row of those may be strewn over all of its ground, a
/// box round them that every line of sight meets.
fn by_place(tris: &super::tris::Tris, among: &mut [u32]) {
    let middle = |i: u32| tris.get(i as usize).map_or([0.0; 3], |t| [0, 1, 2].map(|a| (t.p[0][a] + t.p[1][a] + t.p[2][a]) / 3.0));
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &i in among.iter() {
        let p = middle(i);
        for a in 0..3 {
            (lo[a], hi[a]) = (lo[a].min(p[a]), hi[a].max(p[a]));
        }
    }
    let wide = (0..3).map(|a| hi[a] - lo[a]).fold(0.0, f64::max);
    if !(wide.is_finite() && wide > 0.0) {
        return;
    }
    // Each of the three taking every third bit, 21 bits each.
    let spread = |v: u64| (0..21).fold(0u64, |out, b| out | (v >> b & 1) << (3 * b));
    let key = |i: u32| {
        let p = middle(i);
        (0..3).fold(0u64, |out, a| out | spread(((p[a] - lo[a]) / wide * 2_097_151.0) as u64) << a)
    };
    among.sort_by_cached_key(|&i| (key(i), i));
}

/// Scenes of fewer triangles are looked through whole, which costs less; in tests every scene has a hierarchy.
const FEWEST: usize = if cfg!(test) { 1 } else { 4096 };

impl Scene {
    /// Makes what a pick near a pixel looks through ([`Scene::corner_near`], [`Scene::edge_near`], the face in front), as a
    /// scene's first pick would: for a view to make on the thread that makes its scene, rather than at the first move of the
    /// pointer.
    pub fn ready_for_picks(&self) {
        let _ = self.near();
    }

    /// Whether a pick near a pixel looks through what is there already: made ([`ready_for_picks`](Self::ready_for_picks)), or
    /// not needed. While it isn't, such a pick makes it or waits for the thread making it, seconds on a big model: a view
    /// asks this before a pick for a pointer that only moves.
    pub fn picks_ready(&self) -> bool {
        !self.has_near() || self.near.get().is_some()
    }

    /// Whether the scene is looked through by a hierarchy: not one of few triangles, nor of more than its indexes count.
    fn has_near(&self) -> bool {
        self.tris.len() >= FEWEST && u32::try_from(self.tris.len()).is_ok()
    }

    /// The hierarchy over the scene's triangles' runs, made the first time; none for a scene small enough to look through whole.
    fn near(&self) -> Option<&Near> {
        if !self.has_near() {
            return None;
        }
        Some(self.near.get_or_init(|| {
            let count = self.tris.len();
            // A run ends after RUN triangles, and where the next is another element's.
            let mut starts: Vec<u32> = Vec::with_capacity(count / 4 + 2);
            let mut owner = None;
            for (i, t) in self.tris.iter().enumerate() {
                let last = starts.last().map_or(0, |s| *s as usize);
                if starts.is_empty() || i - last >= RUN || owner != Some(t.owner) {
                    starts.push(i as u32);
                }
                owner = Some(t.owner);
            }
            starts.push(count as u32);
            let mut order: Vec<u32> = (0..count as u32).collect();
            for of_one in
                order.chunk_by_mut(|a, b| self.tris.get(*a as usize).map(|t| t.owner) == self.tris.get(*b as usize).map(|t| t.owner))
            {
                if of_one.len() > RUN {
                    by_place(&self.tris, of_one);
                }
            }
            let mut near = Near { bvh: gpu::Bvh::empty(), starts, order };
            let run = |r: usize| -> (P3, P3) {
                let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for i in near.run(r) {
                    let Some(t) = self.tris.get(i) else { continue };
                    for p in t.p {
                        for a in 0..3 {
                            lo[a] = lo[a].min(p[a]);
                            hi[a] = hi[a].max(p[a]);
                        }
                    }
                }
                (lo, hi)
            };
            let runs = near.starts.len().saturating_sub(1);
            let boxes: Vec<(P3, P3)> = match render_pool() {
                Some(pool) => {
                    use rayon::prelude::*;
                    pool.install(|| (0..runs).into_par_iter().map(run).collect())
                }
                None => (0..runs).map(run).collect(),
            };
            near.bvh = gpu::Bvh::over(&boxes, &|| false).unwrap_or_else(gpu::Bvh::empty);
            near
        }))
    }

    /// Visit the triangles whose run may meet the ray, including those behind its first hit.
    pub(super) fn for_each_triangle_near(&self, k: &Projector, at: (f64, f64), mut visit: impl FnMut(usize)) {
        if let Some(near) = self.near() {
            near.bvh.walk_nearest(&|n| (n.lo, n.hi), &|b| nearest(k, b, at), &mut |r| {
                near.run(r).for_each(&mut visit);
                Some(f64::NEG_INFINITY)
            });
        } else {
            (0..self.tris.len()).for_each(visit);
        }
    }

    /// The triangle nearest the camera at pixel `at`, and how near, as [`Scene::hit`] finds it among them all: the hierarchy
    /// walked nearest first along the line of sight, so what is behind the nearest is never looked at. The first of those as
    /// near wins, as there. None for a scene looked through whole.
    pub(crate) fn hit_near(&self, cam: &Camera, at: (f64, f64), look: &super::Look) -> Option<Option<(f64, usize)>> {
        let near = self.near()?;
        let k = cam.projector();
        let mut best: Option<(f64, usize)> = None;
        near.bvh.walk_nearest(&|n| (n.lo, n.hi), &|b| nearest(&k, b, at), &mut |r| {
            for i in near.run(r) {
                if let Some(z) = self.covers((cam, &k), at, look, i)
                    && best.is_none_or(|(d, j)| z > d || z == d && i < j)
                {
                    best = Some((z, i));
                }
            }
            Some(best.map_or(f64::NEG_INFINITY, |(d, _)| d))
        });
        Some(best)
    }

    /// The surface nearest the camera at pixel `at` that is none of `skip`'s, of what `look` shows and its section box keeps: what
    /// a pick of a new host takes when the element being moved is in front of it. A linked model's there is given as its own,
    /// so it hides what is behind it as it does in the picture. A triangle that runs past the eye is taken where it is in front.
    pub fn surface_past(&self, cam: &Camera, at: (f64, f64), look: &super::Look, skip: &[crate::model::Id]) -> Option<super::Surface> {
        let cut = look.section_box().map(|b| super::Boxed::new(cam, b));
        let k = cam.projector();
        let depth = |i: usize| -> Option<f64> {
            let t = self.tris.get(i).filter(|t| !skip.contains(&t.owner) && t.seen_in(look))?;
            let (parts, count) = k.in_front(&t.p);
            let parts = parts.iter().take(count).filter_map(|w| super::geom::depth_at(super::weighed(&t.p, w).map(|p| k.at(p)), at));
            parts.filter(|z| cut.as_ref().is_none_or(|b| b.keeps(at.0, at.1, *z))).max_by(f64::total_cmp)
        };
        let mut best: Option<(f64, usize)> = None;
        let mut take = |i: usize| {
            if let Some(z) = depth(i).filter(|z| best.is_none_or(|(d, j)| *z > d || *z == d && i < j)) {
                best = Some((z, i));
            }
            best.map_or(f64::NEG_INFINITY, |(d, _)| d)
        };
        match self.near() {
            Some(near) => {
                near.bvh.walk_nearest(&|n| (n.lo, n.hi), &|b| nearest(&k, b, at), &mut |r| {
                    Some(near.run(r).map(&mut take).last().unwrap_or(f64::NEG_INFINITY))
                });
            }
            None => (0..self.tris.len()).for_each(|i| {
                take(i);
            }),
        }
        let t = self.tris.get(best?.1)?;
        super::surface_of(cam, at, t.owner, &t.p)
    }

    /// Whether anything `look` shows at pixel `at` is nearer the camera than `limit`, as [`Scene::hit`] finding something
    /// nearer says: only the boxes that may come nearer are looked in, and the first such triangle ends it. None for a scene
    /// looked through whole.
    pub(crate) fn hidden_near(&self, (cam, k): (&Camera, &Projector), at: (f64, f64), look: &super::Look, limit: f64) -> Option<bool> {
        let near = self.near()?;
        // A little slack, as a triangle's nearness at a pixel is weighed from its corners'.
        let may = |z: f64| z.is_nan() || z + 1e-9 * (1.0 + z.abs()) > limit;
        let mut hidden = false;
        near.bvh.walk_nearest(&|n| (n.lo, n.hi), &|b| nearest(k, b, at).filter(|z| may(*z)), &mut |r| {
            for i in near.run(r) {
                if self.covers((cam, k), at, look, i).is_some_and(|z| z > limit) {
                    hidden = true;
                    return None;
                }
            }
            Some(f64::NEG_INFINITY)
        });
        Some(hidden)
    }

    /// In order, the triangles `look` shows in front at the centre of a pixel within `reach` px (and one more) of pixel `at`,
    /// each as near as a pick finds it there: what a corner or an edge near the pointer may be of, as the eye sees them. The
    /// window is drawn from the hierarchy nearest first, and a box behind what every pixel of it shows is never looked in;
    /// `every`, or for a scene looked through whole, from every triangle.
    pub(crate) fn seen_near(&self, cam: &Camera, at: (f64, f64), reach: f64, look: &super::Look, every: bool) -> Vec<usize> {
        let k = cam.projector();
        let side = (reach.clamp(0.0, 64.0) + 1.0).floor() as i64;
        let (cx, cy) = (at.0.floor() as i64, at.1.floor() as i64);
        let wide = (2 * side + 1) as usize;
        // Each pixel's nearness and triangle, the nearest and the first of as near winning, as a pick's.
        let mut window: Vec<Option<(f64, usize)>> = vec![None; wide * wide];
        let draw = |i: usize, window: &mut Vec<Option<(f64, usize)>>| {
            let Some(q) = self.projected(&k, look, i) else { return };
            let (x0, x1) = (q.iter().map(|v| v.0).fold(f64::INFINITY, f64::min), q.iter().map(|v| v.0).fold(f64::NEG_INFINITY, f64::max));
            let (y0, y1) = (q.iter().map(|v| v.1).fold(f64::INFINITY, f64::min), q.iter().map(|v| v.1).fold(f64::NEG_INFINITY, f64::max));
            if !(x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) {
                return;
            }
            let span = |lo: f64, hi: f64, c: i64| ((lo - 0.5).ceil() as i64).max(c - side)..=((hi - 0.5).floor() as i64).min(c + side);
            for py in span(y0, y1, cy) {
                for px in span(x0, x1, cx) {
                    let centre = (px as f64 + 0.5, py as f64 + 0.5);
                    let Some(z) = self.depth_at(cam, &q, centre, look) else { continue };
                    let slot = ((py - cy + side) as usize) * wide + (px - cx + side) as usize;
                    if let Some(w) = window.get_mut(slot)
                        && w.is_none_or(|(d, j)| z > d || z == d && i < j)
                    {
                        *w = Some((z, i));
                    }
                }
            }
        };
        match self.near().filter(|_| !every) {
            Some(near) => {
                // The window's furthest nearness, once every pixel shows something: no box behind it can show in it.
                let furthest = |window: &Vec<Option<(f64, usize)>>| {
                    window.iter().try_fold(f64::INFINITY, |m, w| w.map(|(z, _)| m.min(z))).unwrap_or(f64::NEG_INFINITY)
                };
                let margin = side as f64 + 1.5;
                let mid = (cx as f64 + 0.5, cy as f64 + 0.5);
                let window = std::cell::RefCell::new(window);
                // A box is looked in where a pixel of the window its picture covers shows nothing as near as it may come.
                let reach = |b: (P3, P3)| -> Option<f64> {
                    let (z, rect) = nearest_where(&k, b, mid, margin)?;
                    let Some([x0, y0, x1, y1]) = rect else { return Some(z) };
                    let w = window.borrow();
                    let span =
                        |lo: f64, hi: f64, c: i64| ((lo - 0.5).floor() as i64).max(c - side)..=((hi - 0.5).ceil() as i64).min(c + side);
                    let behind = |d: f64| z + 1e-9 * (1.0 + z.abs()) < d;
                    let hidden = span(y0, y1, cy).all(|py| {
                        span(x0, x1, cx).all(|px| {
                            let slot = ((py - cy + side) as usize) * wide + (px - cx + side) as usize;
                            w.get(slot).copied().flatten().is_some_and(|(d, _)| behind(d))
                        })
                    });
                    (!hidden).then_some(z)
                };
                near.bvh.walk_nearest(&|n| (n.lo, n.hi), &reach, &mut |r| {
                    let mut w = window.borrow_mut();
                    for i in near.run(r) {
                        draw(i, &mut w);
                    }
                    Some(furthest(&w))
                });
                let mut seen: Vec<usize> = window.into_inner().into_iter().flatten().map(|(_, i)| i).collect();
                seen.sort_unstable();
                seen.dedup();
                seen
            }
            None => {
                for i in 0..self.tris.len() {
                    draw(i, &mut window);
                }
                let mut seen: Vec<usize> = window.into_iter().flatten().map(|(_, i)| i).collect();
                seen.sort_unstable();
                seen.dedup();
                seen
            }
        }
    }

    /// In order, as [`Scene::edges`] lists them, the edges that are sides of triangles of `seen` and pass within `reach` px
    /// (and one more) of pixel `at`. Each side's other triangles are found in the hierarchy by the side's own box, so the edges
    /// are those of the whole scene's list; `every`, or for a scene looked through whole, read from that list.
    pub(crate) fn edges_seen(&self, cam: &Camera, at: (f64, f64), reach: f64, seen: &[usize], every: bool) -> Vec<(usize, [P3; 2])> {
        let k = cam.projector();
        let q = |p: P3| p.map(|x| (x * 1e3).round() as i64);
        let within = |a: P3, b: P3| {
            let Some([a, b]) = k.line_in_front(a, b) else { return false };
            let ((ax, ay, _), (bx, by, _)) = (k.at(a), k.at(b));
            let (dx, dy) = (bx - ax, by - ay);
            let l = dx * dx + dy * dy;
            let t = if l > 0.0 { (((at.0 - ax) * dx + (at.1 - ay) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
            let d = (ax + dx * t - at.0).hypot(ay + dy * t - at.1);
            !d.is_finite() || d <= reach + 1.0
        };
        let corner = |i: usize, c: usize| self.tris.get(i).and_then(|t| t.p.get(c % 3).copied()).unwrap_or_default();
        // The sides of what is seen that pass near, by their corners to a micron, as `edges` names them.
        let mut sides: Vec<Side> = Vec::new();
        for &i in seen {
            for c in 0..3 {
                let (a, b) = (corner(i, c), corner(i, c + 1));
                let (qa, qb) = (q(a), q(b));
                if qa != qb && within(a, b) {
                    sides.push((qa.min(qb), qa.max(qb)));
                }
            }
        }
        sides.sort_unstable();
        sides.dedup();
        let order =
            |x: &(usize, [P3; 2]), y: &(usize, [P3; 2])| x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal));
        let Some(near) = self.near().filter(|_| !every) else {
            return self
                .edges()
                .iter()
                .filter(|(i, [a, b])| sides.binary_search(&(q(*a).min(q(*b)), q(*a).max(q(*b)))).is_ok() && self.tris.get(*i).is_some())
                .copied()
                .collect();
        };
        let plane = |side: usize| self.planes.get(side / 3).copied();
        if sides.is_empty() {
            return Vec::new();
        }
        // Every triangle with one of these sides, its box holding the side: found in one walk, the boxes the sides' together
        // miss left first.
        let boxes: Vec<(P3, P3)> = sides
            .iter()
            .map(|(qa, qb)| {
                ([0, 1, 2].map(|a| qa[a].min(qb[a]) as f64 / 1e3 - 2e-3), [0, 1, 2].map(|a| qa[a].max(qb[a]) as f64 / 1e3 + 2e-3))
            })
            .collect();
        let all = boxes.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), (l, h)| {
            ([0, 1, 2].map(|a| lo[a].min(l[a])), [0, 1, 2].map(|a| hi[a].max(h[a])))
        });
        let apart = |b: &(P3, P3), c: &(P3, P3)| (0..3).any(|a| b.1[a] < c.0[a] || b.0[a] > c.1[a]);
        let misses = |b: (P3, P3)| apart(&b, &all) || boxes.iter().all(|c| apart(&b, c));
        let mut on: Vec<(Side, usize)> = Vec::new();
        near.bvh.walk(&|n| (n.lo, n.hi), &misses, &mut |r| {
            for i in near.run(r) {
                let Some(t) = self.tris.get(i) else { continue };
                for c in 0..3 {
                    let (a, b) = (q(t.p[c]), q(t.p[(c + 1) % 3]));
                    let key = (a.min(b), a.max(b));
                    if a != b && sides.binary_search(&key).is_ok() {
                        on.push((key, i * 3 + c));
                    }
                }
            }
        });
        on.sort_unstable();
        on.dedup();
        let mut edges: Vec<(usize, [P3; 2])> = on
            .chunk_by(|a, b| a.0 == b.0)
            .filter(|on| !matches!(on, [x, y] if plane(x.1) == plane(y.1)))
            .filter_map(|on| {
                let (i, c) = (on.first()?.1 / 3, on.first()?.1 % 3);
                Some((i, [corner(i, c), corner(i, c + 1)]))
            })
            .collect();
        edges.sort_by(order);
        edges.dedup();
        edges
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Camera, Look, Scene};
    use crate::engine::Session;

    /// Every pixel's corner, edge and face found through the hierarchy is the one found among all of the scene, from far and from
    /// within, in parallel and in perspective, on the house and on a tower.
    #[test]
    fn what_is_near_a_pixel_through_the_hierarchy_is_what_the_whole_scene_has_there() {
        let mut house = Session::new();
        house
            .script(
                r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
                   door {"at": [2000, 0]}
                   window {"at": [8000, 3000]}
                   floor {}
                   wall {"points": [[4000,0],[4000,6000]]}"#,
            )
            .unwrap();
        let tower = crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 1).unwrap();
        let look = Look::default();
        let mut asked = 0;
        // The house at every 7th pixel; the tower, whose twins look through all of it at each, at every 31st.
        for (model, step) in [(&house.model, 7), (&std::sync::Arc::new(tower), 31)] {
            let scene = Scene::new(model);
            let fit = scene.fit(30.0, 25.0, 320, 200);
            let cams = [
                fit,
                Camera { lens: Some(35.0), ..fit },
                Camera { lens: Some(24.0), scale: fit.scale * 6.0, ..fit },
                Camera { azimuth: 200.0, elevation: -10.0, ..fit },
            ];
            for cam in cams {
                assert!(scene.near().is_some(), "a scene in tests has a hierarchy");
                for y in (0..200).step_by(step) {
                    for x in (0..320).step_by(step) {
                        let at = (f64::from(x) + 0.3, f64::from(y) + 0.6);
                        assert_eq!(
                            scene.corner_near(&cam, at, 12.0, &look),
                            scene.corner_near_every(&cam, at, 12.0, &look),
                            "corner at {at:?}"
                        );
                        assert_eq!(scene.edge_near(&cam, at, 8.0, &look), scene.edge_near_every(&cam, at, 8.0, &look), "edge at {at:?}");
                        assert_eq!(scene.hit(&cam, at, &look), scene.hit_every(&cam, at, &look), "face at {at:?}");
                        asked += 1;
                    }
                }
            }
        }
        assert!(asked > 1000);
    }

    /// A survey's triangles come in no order over the ground: the hierarchy still holds together those that lie together.
    #[test]
    fn a_ground_is_held_in_runs_of_triangles_that_lie_together() {
        let mut s = crate::engine::Session::new();
        let mut rng = crate::site::scatter::Rng::new(11);
        let points: Vec<_> =
            (0..3000).map(|_| serde_json::json!([rng.unit() * 60_000.0, rng.unit() * 60_000.0, rng.unit() * 400.0])).collect();
        let square = serde_json::json!([[0, 0], [60000, 0], [60000, 60000], [0, 60000]]);
        s.execute("toposolid", &serde_json::json!({"boundary": square, "points": points})).unwrap();
        let scene = Scene::new(&s.model);
        let near = scene.near().unwrap();
        // How many times over the boxes round `runs` cover the ground, in plan.
        let over = |runs: &[Vec<usize>]| {
            let boxes = runs.iter().map(|run| {
                let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for p in run.iter().filter_map(|i| scene.tris.get(*i)).flat_map(|t| t.p) {
                    for a in 0..2 {
                        (lo[a], hi[a]) = (lo[a].min(p[a]), hi[a].max(p[a]));
                    }
                }
                (hi[0] - lo[0]) * (hi[1] - lo[1])
            });
            boxes.sum::<f64>() / 60_000.0f64.powi(2)
        };
        let runs: Vec<Vec<usize>> = (0..near.starts.len() - 1).map(|r| near.run(r).collect()).collect();
        let mut every: Vec<usize> = runs.concat();
        every.sort_unstable();
        assert!(every.into_iter().eq(0..scene.tris.len()), "each triangle in one run");
        // The top and the bottom each cover the ground once.
        let in_their_order: Vec<Vec<usize>> = (0..scene.tris.len()).collect::<Vec<_>>().chunks(super::RUN).map(<[usize]>::to_vec).collect();
        let (now, before) = (over(&runs), over(&in_their_order));
        println!("the boxes cover the ground {now:.1} times over, {before:.1} in the triangles' own order");
        assert!(now < 12.0 && now * 2.0 < before, "{now:.1} times over, {before:.1} in their own order");
    }
}
