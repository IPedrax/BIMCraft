//! Depth-ordered project owners beneath a pointer, including those covered by another owner.
use super::*;

/// One project owner under the pointer. Its projected edges let the view light it through the covering geometry.
#[derive(Clone, Debug)]
pub struct PickCandidate {
    pub id: Id,
    pub edges: Vec<[P2; 2]>,
    depth: f64,
}

/// Trim a section line to its near and far planes before clipping its projection to the crop region.
fn clip_line_depth((mut a, mut b): (Px, Px), clip: &Clip) -> Option<(Px, Px)> {
    let lerp = |a: Px, b: Px, depth: f64| {
        let t = (depth - a.2) / (b.2 - a.2);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, depth)
    };
    if a.2 > b.2 {
        std::mem::swap(&mut a, &mut b);
    }
    let far = clip.far.map_or(f64::NEG_INFINITY, |depth| clip.near - depth);
    if b.2 < far || a.2 > clip.near {
        return None;
    }
    if a.2 < far {
        a = lerp(a, b, far);
    }
    if b.2 > clip.near {
        b = lerp(a, b, clip.near);
    }
    Some((a, b))
}

struct Ray<'a> {
    camera: &'a Camera,
    section: Option<&'a Clip>,
    look: &'a Look,
    boxed: Option<Boxed>,
    at: P2,
    /// How far, in pixels, a line or an edge may pass from the pointer and still be under it: none in a section, whose lines
    /// are its picture's.
    reach: Option<f64>,
    project: Projector,
    hits: BTreeMap<Id, PickCandidate>,
}

impl<'a> Ray<'a> {
    fn new(camera: &'a Camera, section: Option<&'a Clip>, look: &'a Look, (x, y): (f64, f64), reach: Option<f64>) -> Self {
        let boxed = look.section_box().filter(|_| section.is_none()).map(|b| Boxed::new(camera, b));
        let at = P2(x.floor() + 0.5, y.floor() + 0.5);
        Self { camera, section, look, boxed, at, reach, project: camera.projector(), hits: BTreeMap::new() }
    }

    fn may_hit(&self, bounds: &[P3; 2]) -> bool {
        let P2(x, y) = self.at;
        let m = self.reach.map_or(3., |r| r.max(3.));
        Tiles::screen(&self.project, bounds).is_none_or(|[x0, x1, y0, y1, ..]| x >= x0 - m && x <= x1 + m && y >= y0 - m && y <= y1 + m)
    }

    /// How near the camera the nearest of `lines` within the reach is, at its point nearest the pointer.
    fn reached(&self, lines: &[([P2; 2], f64)]) -> Option<f64> {
        let reach = self.reach?;
        lines.iter().filter(|([a, b], _)| geom::dist_to_segment(self.at, *a, *b) <= reach).map(|(_, z)| *z).max_by(f64::total_cmp)
    }

    fn contains(&self, x: f64, y: f64, depth: f64) -> bool {
        depth.is_finite()
            && match self.section {
                Some(c) => {
                    depth <= c.near
                        && c.far.is_none_or(|far| depth >= c.near - far)
                        && (c.x.0..=c.x.1).contains(&x)
                        && (c.y.0..=c.y.1).contains(&y)
                }
                None => self.boxed.as_ref().is_none_or(|b| b.keeps(x, y, depth)),
            }
    }

    fn face_depth(&self, points: &[P3; 3]) -> Option<f64> {
        let (parts, count) = self.project.in_front(points);
        let at = (self.at.0, self.at.1);
        parts[..count]
            .iter()
            .filter_map(|weights| {
                let tri = weighed(points, weights).map(|p| self.project.at(p));
                geom::depth_at(tri, at).filter(|z| self.contains(at.0, at.1, *z))
            })
            .max_by(f64::total_cmp)
    }

    /// Clip the line in the same camera, section range and crop that produced the picture.
    fn projected_line(&self, ends: [P3; 2]) -> Option<(Px, Px)> {
        let [a, b] = match self.section {
            Some(_) => ends,
            None => self.boxed.as_ref().map_or(Some(ends), |b| within(ends[0], ends[1], (b.lo, b.hi)))?,
        };
        let [a, b] = self.camera.in_front(a, b)?;
        let segment = (self.project.at(a), self.project.at(b));
        self.section.map_or(Some(segment), |c| clip_line_depth(segment, c))
    }

    fn line(&self, ends: [P3; 2]) -> Option<([P2; 2], f64)> {
        let (a, b) = self.projected_line(ends)?;
        let (p, q) = (P2(a.0, a.1), P2(b.0, b.1));
        let (lo, hi) = self
            .section
            .map_or((P2(0., 0.), P2(self.camera.width.into(), self.camera.height.into())), |c| (P2(c.x.0, c.y.0), P2(c.x.1, c.y.1)));
        let (start, end) = clip(p, q, lo, hi)?;
        let t = geom::param_on_segment(self.at, p, q);
        Some(([start, end], a.2 + (b.2 - a.2) * t))
    }

    fn wire_hit(&self, [a, b]: [P2; 2]) -> bool {
        let at = (self.at.0.floor() as i64, self.at.1.floor() as i64);
        geom::dist_to_segment(self.at, a, b) <= 4. && wire_pixels(a, b).any(|(x, y)| (x - at.0).abs() <= 2 && (y - at.1).abs() <= 2)
    }

    fn line_depth(&self, ends: [P3; 2], wide: u8) -> Option<f64> {
        self.sampled_line_depth(self.projected_line(ends)?, wide)
    }

    fn sampled_line_depth(&self, (a, b): (Px, Px), wide: u8) -> Option<f64> {
        if geom::dist_to_segment(self.at, P2(a.0, a.1), P2(b.0, b.1)) > 2. {
            return None;
        }
        let size = (self.camera.width as usize, self.camera.height as usize);
        let pixel = self.at.1.floor() as usize * size.0 + self.at.0.floor() as usize;
        let mut depth: Option<f64> = None;
        outline_samples(a, b, size, wide, |k, z| {
            if k == pixel && self.contains(self.at.0, self.at.1, z) {
                depth = Some(depth.map_or(z, |d| d.max(z)));
            }
        });
        depth
    }

    fn add(&mut self, id: Id, depth: f64, lines: Vec<[P2; 2]>) {
        let h = self.hits.entry(id).or_insert_with(|| PickCandidate { id, depth, edges: Vec::new() });
        h.depth = h.depth.max(depth);
        h.edges.extend(lines);
    }

    fn owner(&mut self, id: Id, triangles: impl Iterator<Item = Tri> + Clone) {
        if crate::link::is_linked(id) || !self.look.shows(id) {
            return;
        }
        let wire = self.section.is_none() && self.look.style() == VisualStyle::Wireframe;
        let look = self.look;
        let shown = |t: &Tri| t.seen_in(look);
        let mut depth =
            if wire { None } else { triangles.clone().filter(shown).filter_map(|t| self.face_depth(&t.p)).max_by(f64::total_cmp) };
        if depth.is_none() && !wire && self.reach.is_none() {
            return;
        }
        // Restrict edge extraction to this actual occurrence so coincident outlines keep both identities.
        let triangles: Vec<_> = triangles.filter(shown).collect();
        let planes = planes(&triangles).into_iter().map(plane_number).collect();
        let part = Scene { planes, ..Scene::bare(triangles) };
        let lines: Vec<_> = part.edges().iter().filter_map(|(_, seg)| self.line(*seg)).collect();
        if wire {
            depth = lines.iter().filter(|(line, _)| self.wire_hit(*line)).map(|(_, z)| *z).max_by(f64::total_cmp);
        } else if depth.is_none() {
            // Beside its faces, an edge of it within the reach.
            depth = self.reached(&lines);
        }
        if let Some(z) = depth {
            self.add(id, z, lines.into_iter().map(|(line, _)| line).collect());
        }
    }

    fn strokes(&mut self, strokes: &[Stroke]) {
        let cut = self.boxed.as_ref().map(|b| (b.lo, b.hi));
        let wire = self.section.is_none() && self.look.style() == VisualStyle::Wireframe;
        for stroke in strokes {
            if crate::link::is_linked(stroke.owner)
                || !self.look.shows(stroke.owner)
                || !self.look.forms_show(stroke.vis, false)
                || self.look.line_edge(stroke.owner, stroke.sub, EDGE).is_none()
            {
                continue;
            }
            let Some((a, b)) = projected_stroke(self.camera, cut, self.section, stroke.ends) else { continue };
            let edge = [P2(a.0, a.1), P2(b.0, b.1)];
            let depth = if wire {
                self.wire_hit(edge).then(|| {
                    let t = geom::param_on_segment(self.at, edge[0], edge[1]);
                    a.2 + (b.2 - a.2) * t
                })
            } else {
                let t = geom::param_on_segment(self.at, edge[0], edge[1]);
                self.reached(&[(edge, a.2 + (b.2 - a.2) * t)]).or_else(|| self.sampled_line_depth((a, b), 1))
            };
            if let Some(z) = depth {
                self.add(stroke.owner, z, vec![edge]);
            }
        }
    }

    fn scans(&mut self, scans: &[Scan]) {
        let kept: Vec<_> = scans.iter().filter(|s| self.look.shows(s.owner)).collect();
        let step = every(kept.iter().map(|s| s.points.len()).sum());
        for scan in kept {
            if crate::link::is_linked(scan.owner) {
                continue;
            }
            let target = (self.at.0.floor() as i64, self.at.1.floor() as i64);
            let z = scan
                .points
                .iter()
                .step_by(step)
                .filter_map(|p| {
                    let (x, y, z) = self.project.at(scan.place(*p));
                    let (px, py) = dot_at((x, y, z), (self.camera.width as usize, self.camera.height as usize))?;
                    ((px..px + DOT as i64).contains(&target.0) && (py..py + DOT as i64).contains(&target.1) && self.contains(x, y, z))
                        .then_some(z)
                })
                .max_by(f64::total_cmp);
            if let Some(z) = z {
                let mut outline = Vec::new();
                for i in 0..8 {
                    for bit in [1, 2, 4] {
                        if i & bit == 0
                            && let Some((line, _)) = self.line([scan.corners[i], scan.corners[i | bit]])
                        {
                            outline.push(line);
                        }
                    }
                }
                self.add(scan.owner, z, outline);
            }
        }
    }

    fn finish(self) -> Vec<PickCandidate> {
        let mut hits: Vec<_> = self.hits.into_values().collect();
        hits.sort_by(|a, b| b.depth.total_cmp(&a.depth).then(a.id.cmp(&b.id)));
        hits
    }
}

/// What kind of thing a [`PointerCandidate`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum PointerKind {
    /// A model line: a family's, or a toposolid's.
    Line,
    /// An element's edge.
    Edge,
}

/// Something thin near the pointer that the camera sees ([`Scene::pointer_candidates`]): whose it is, which part of it, how far
/// from the pointer it passes and how near the camera it is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerCandidate {
    pub owner: Id,
    /// A part of the owner picked apart from it (none for its lines and edges, which pick the owner whole).
    pub part: Option<u32>,
    pub kind: PointerKind,
    /// How far from the pointer it passes, in pixels.
    pub off: f64,
    /// How near the camera it is at its point nearest the pointer, as the camera's projection gives depth.
    pub depth: f64,
}

impl PointerCandidate {
    /// What tells candidates apart: the owner and the part of it, so two parts of one owner stay two.
    pub fn key(&self) -> (Id, Option<u32>) {
        (self.owner, self.part)
    }
}

/// Whether element `id` of `m` is hosted in `host`, itself or by what it is hosted in: a window in a wall, a shared component
/// nested in one that stands on it.
fn hosted_in(m: &Model, id: Id, host: Id) -> bool {
    let up = |id: Id| match m.elements.get(id) {
        Some(Element::Nested(n)) => m.elements.id(n.host),
        _ => m.host_of(id),
    };
    // Hosts are few deep; a model read from a file could have them in a ring.
    std::iter::successors(up(id), |id| up(*id)).take(16).any(|id| id == host)
}

impl Scene {
    /// What a click at pixel `at` takes of the [`pointer_candidates`](Self::pointer_candidates) within `reach` pixels: as a plan
    /// picks a line near the pointer, so what is thin needn't be hit on its pixel. `under` is what the picture shows at the
    /// pixel itself, and how near the camera (infinitely near for what has no surface there, a level's mark or a line on its
    /// pixel, which then stays picked): a line on that or in front of it wins over it, an edge only in front of it and of
    /// another owner (an edge where two faces meet is not taken from the face under the pointer), and not of what that is hosted
    /// in, `m` being the model this scene is of: a wall's opening stands in front of its window's glass, which keeps its pick
    /// beside the rim. A line on the element under the pointer is picked as far on either side of it, though seen aslant the
    /// face is nearer the camera on one: what the view shows at the line itself says so. Nothing in a wireframe, which picks its
    /// lines its own way.
    pub fn line_at(
        &self,
        m: &Model,
        cam: &Camera,
        at: (f64, f64),
        reach: f64,
        look: &Look,
        under: Option<(Id, f64)>,
    ) -> Option<PointerCandidate> {
        if look.style() == VisualStyle::Wireframe || under.is_some_and(|(_, z)| z == f64::INFINITY) {
            return None;
        }
        // Nearest first, so what hides a line is looked for only until one is taken.
        self.candidates_on_screen(cam, at, reach, look).find_map(|(c, on)| {
            let taken = under.is_none_or(|(id, z)| {
                let slack = cam.slack(1.5, z);
                match c.kind {
                    PointerKind::Edge => c.owner != id && c.depth > z + slack && !hosted_in(m, id, c.owner),
                    PointerKind::Line => c.depth + slack >= z || self.shows_at(cam, on, look, id),
                }
            });
            taken.then_some(c)
        })
    }

    /// Whether what the view shows in front at pixel `at` is element `id`.
    fn shows_at(&self, cam: &Camera, at: (f64, f64), look: &Look, id: Id) -> bool {
        self.hit(cam, at, look).and_then(|(_, i)| self.tris.get(i)).is_some_and(|t| t.owner == id)
    }

    /// The thin things `look` shows within `reach` pixels of pixel `at` where the camera sees them (nothing nearer the camera
    /// hides them): the model lines and the elements' edges, nearest the pixel first, of as near the nearer the camera. What
    /// click, hover and Tab take near the pointer; another kind joins them by adding its own before the sort. Every one is
    /// listed: a caller that wants each once keeps the first of each [`key`](PointerCandidate::key).
    pub fn pointer_candidates(&self, cam: &Camera, at: (f64, f64), reach: f64, look: &Look) -> Vec<PointerCandidate> {
        self.candidates_on_screen(cam, at, reach, look).map(|(c, _)| c).collect()
    }

    /// The [`pointer_candidates`](Self::pointer_candidates), each with its point nearest the pointer, in pixels. Whether a
    /// line is hidden is looked for as it is asked for: a ground's contours and folds are many near one pixel.
    fn candidates_on_screen<'a>(
        &'a self,
        cam: &'a Camera,
        at: (f64, f64),
        reach: f64,
        look: &'a Look,
    ) -> impl Iterator<Item = (PointerCandidate, (f64, f64))> + use<'a> {
        let k = cam.projector();
        let pointer = P2(at.0, at.1);
        let line = |owner, off, depth| PointerCandidate { owner, part: None, kind: PointerKind::Line, off, depth };
        let mut near: Vec<(PointerCandidate, (f64, f64))> = self
            .strokes
            .iter()
            .filter(|_| look.style() != VisualStyle::Wireframe)
            .filter(|s| {
                look.shows(s.owner)
                    && !crate::link::is_linked(s.owner)
                    && look.forms_show(s.vis, false)
                    && look.line_edge(s.owner, s.sub, EDGE).is_some()
            })
            .filter_map(|s| {
                let (a, b) = projected_stroke(cam, look.section_box(), None, s.ends)?;
                let (p, q) = (P2(a.0, a.1), P2(b.0, b.1));
                let off = geom::dist_to_segment(pointer, p, q);
                let t = geom::param_on_segment(pointer, p, q);
                let on = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
                (off <= reach).then(|| (line(s.owner, off, on.2), (on.0, on.1)))
            })
            .collect();
        let faces = if look.style() == VisualStyle::Wireframe { Vec::new() } else { self.seen_near(cam, at, reach, look, false) };
        let edges = self.edges_seen(cam, at, reach, &faces, false);
        // The edges are of those the camera sees already.
        near.extend(self.edges_among(cam, at, reach, look, &edges, false).filter_map(|(i, _, p)| {
            let (x, y, z) = k.at(p);
            let owner = self.tris.get(i)?.owner;
            Some((PointerCandidate { owner, part: None, kind: PointerKind::Edge, off: (x - at.0).hypot(y - at.1), depth: z }, (x, y)))
        }));
        near.sort_by(|(a, _), (b, _)| a.off.total_cmp(&b.off).then(b.depth.total_cmp(&a.depth)));
        near.into_iter().filter(move |(c, on)| {
            c.kind != PointerKind::Line || self.unhidden((cam, &k), *on, look, c.depth + 1.0 + 2.0 / cam.scale.max(1e-9), false)
        })
    }

    /// On Tab, resolve each distinct owner intersecting this pixel through the displayed 3D camera, nearest first.
    #[allow(clippy::too_many_arguments)]
    pub fn pick_all(
        &self,
        cam: &Camera,
        at: (f64, f64),
        look: &Look,
        caps: Option<&Caps>,
        tints: &[(Id, Rgb)],
        reach: f64,
        detail: &Detail,
    ) -> Vec<PickCandidate> {
        if !(at.0 >= 0. && at.1 >= 0. && at.0 < f64::from(cam.width) && at.1 < f64::from(cam.height)) {
            return Vec::new();
        }
        let mut ray = Ray::new(cam, None, look, at, Some(reach));
        for span in &self.spans {
            if ray.may_hit(&span.bounds) {
                ray.owner(span.id, span.at.clone().filter_map(|i| self.tris.get(i)));
            }
        }
        ray.strokes(&self.strokes);
        if look.style() == VisualStyle::Wireframe {
            return ray.finish();
        }
        // A scope box's fine, dashed lines use the same reach as the ordinary front pick.
        for (id, lines) in &self.boxes {
            if !look.shows(*id) || crate::link::is_linked(*id) {
                continue;
            }
            let lines: Vec<_> = lines.iter().filter_map(|line| ray.line(*line)).collect();
            if let Some(z) = ray.reached(&lines) {
                ray.add(*id, z, lines.into_iter().map(|(line, _)| line).collect());
            }
        }
        ray.scans(&self.scans);
        ray.scans(&detail.scans);
        // Caps are already cut to the box. Level heads sit just outside its clipped datum corners.
        let bounded = ray.boxed.take().map(|b| levels_in(&self.levels, (b.lo, b.hi)));
        if let Some(caps) = caps {
            let mut hit_caps = BTreeSet::new();
            for tri in &caps.tris {
                if look.shows(tri.owner)
                    && !crate::link::is_linked(tri.owner)
                    && let Some(z) = ray.face_depth(&tri.p)
                {
                    ray.add(tri.owner, z, Vec::new());
                    hit_caps.insert(tri.owner);
                }
            }
            for &(line, _, owner) in &caps.lines {
                if hit_caps.contains(&owner)
                    && let Some((edge, _)) = ray.line(line)
                    && let Some(candidate) = ray.hits.get_mut(&owner)
                {
                    candidate.edges.push(edge);
                }
            }
        }
        for mark in level_marks(bounded.as_deref().unwrap_or(&self.levels), cam, head_unit(&self.levels), &|id| {
            look.shows(id).then(|| (EDGE, tints.iter().any(|(owner, _)| *owner == id)))
        }) {
            let lines: Vec<_> = mark.lines.iter().filter_map(|(s, _)| ray.line(*s)).collect();
            let [a, b, c, d] = mark.head;
            let z = ray
                .face_depth(&[a, b, c])
                .or_else(|| ray.face_depth(&[a, c, d]))
                .or_else(|| mark.lines.iter().filter_map(|(ends, wide)| ray.line_depth(*ends, *wide)).max_by(f64::total_cmp));
            if let Some(z) = z {
                ray.add(mark.id, z, lines.into_iter().map(|(line, _)| line).collect());
            }
        }
        ray.finish()
    }

    /// Element `owner`'s own surface that pixel `at` of a section shows, of what the section keeps of it: where
    /// [`section_pick_all`](Self::section_pick_all) finds that one element, without going through the others; and which of its
    /// faces that is, as paint names them ([`gpu::Hit::face`]). No face where the section cuts it: what shows there is the cut, over
    /// the inside of a face beyond.
    pub(crate) fn section_face(
        m: &Model,
        (solids, ranges, ..): Work<'_>,
        (cam, clip, fine): SectionView<'_>,
        look: &Look,
        owner: Id,
        at: (f64, f64),
    ) -> Option<(Surface, Option<&'static str>)> {
        if crate::link::is_linked(owner)
            || !look.shows(owner)
            || !(at.0 >= 0. && at.1 >= 0. && at.0 < f64::from(cam.width) && at.1 < f64::from(cam.height))
        {
            return None;
        }
        let ray = Ray::new(cam, Some(clip), look, at, None);
        let mut components = crate::component_geometry::Components::for_section(m, fine);
        let mut tris = Vec::new();
        section_object(m, owner, ranges.get(&owner).cloned().unwrap_or(0..0), solids, look, &mut components, &mut tris);
        let seen = tris.iter().filter(|t| t.seen_in(look)).filter_map(|t| Some((ray.face_depth(&t.p)?, t)));
        let (depth, tri) = seen.max_by(|a, b| a.0.total_cmp(&b.0))?;
        // The ray goes through the pixel's middle, and the depth is that point's.
        let middle = (ray.at.0, ray.at.1);
        let on = surface_of(cam, middle, owner, &tri.p)?;
        // Seen from inside, of an element that comes before the line: cut there. A mesh made inside out may be seen so uncut.
        let [a, b, c] = tri.p;
        let inside = dot(cross(sub(b, a), sub(c, a)), cam.axes().0) < 0.0;
        let before = |t: &Tri| t.p.iter().any(|p| cam.project(*p).2 > clip.near + TOL);
        let cut = inside && tris.iter().any(before);
        let face = (!cut).then(|| rules_of(m, std::iter::once(owner)).get(&owner).map_or("", |r| r.face(&tri.p)));
        Some((Surface { at: cam.point_at(middle, depth), ..on }, face))
    }

    pub(crate) fn section_pick_all(
        m: &Model,
        (solids, ranges, placed, boxes): Work<'_>,
        (cam, clip, fine): SectionView<'_>,
        look: &Look,
        at: (f64, f64),
    ) -> Vec<PickCandidate> {
        if !(at.0 >= 0. && at.1 >= 0. && at.0 < f64::from(cam.width) && at.1 < f64::from(cam.height)) {
            return Vec::new();
        }
        let mut ray = Ray::new(cam, Some(clip), look, at, None);
        let mut components = crate::component_geometry::Components::for_section(m, fine);
        for ((id, _), bounds) in placed.iter().zip(boxes) {
            if !look.shows(*id) || matches!(m.elements.get(*id), Some(Element::Mass(_))) {
                continue;
            }
            if section_component_bounds(m, *id, *bounds, fine).as_ref().is_some_and(|b| !ray.may_hit(b)) {
                continue;
            }
            let mut tris = Vec::new();
            section_object(m, *id, ranges.get(id).cloned().unwrap_or(0..0), solids, look, &mut components, &mut tris);
            ray.owner(*id, tris.into_iter());
        }
        ray.strokes(&strokes_of(m));
        ray.scans(&scans_of(m));
        let (detail, _) = crate::render::from_cache(|| crate::render::scan_detail_for(m, cam, look));
        ray.scans(&detail.scans);
        ray.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::Session,
        render::{SectionWork, View, section_pick_all},
    };
    use serde_json::json;

    fn line_only_component(s: &mut Session) -> Id {
        s.execute(
            "family",
            &json!({
                "name": "Stroke", "category": "generic", "types": {"A": {}},
                "model_lines": [{
                    "start": [-500, 0, 1400], "end": [500, 0, 1400],
                    "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()},
                }],
            }),
        )
        .unwrap();
        s.execute("component", &json!({"family": "Stroke", "at": [2500, 1400]})).unwrap()["id"].as_u64().unwrap()
    }

    /// A component whose family is one model line, `name`'s, at height `z`, 1 m long along x about the component's point.
    fn line_at_height(s: &mut Session, name: &str, z: f64) -> Id {
        s.execute(
            "family",
            &json!({
                "name": name, "category": "generic", "types": {"A": {}},
                "model_lines": [{
                    "start": [-500, 0, z], "end": [500, 0, z],
                    "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()},
                }],
            }),
        )
        .unwrap();
        s.execute("component", &json!({"family": name, "at": [2500, 1400]})).unwrap()["id"].as_u64().unwrap()
    }

    /// Looking north at the model lines, a tenth of a pixel to the millimetre.
    fn north() -> Camera {
        Camera {
            azimuth: -90.,
            elevation: 0.,
            scale: 0.1,
            target: [2500., 1400., 1400.],
            width: 400,
            height: 320,
            lens: None,
            oblique: None,
        }
    }

    /// What a click at `at` takes in the processor's picture of `scene`: a line near it, else what the pixel shows.
    fn click(m: &Model, scene: &Scene, cam: &Camera, look: &Look, at: (f64, f64)) -> Option<Id> {
        let image = scene.render_in(cam, &[], look);
        let hit = image.pick(at.0, at.1);
        let under = hit.map(|id| (id, scene.surface_in(&image, cam, at).map_or(f64::INFINITY, |s| cam.project(s.at).2)));
        scene.line_at(m, cam, at, 6., look, under).map(|c| c.owner).or(hit)
    }

    #[test]
    fn a_model_line_is_picked_within_the_reach_of_the_pointer_and_not_beyond_it() {
        let mut s = Session::new();
        let line = line_at_height(&mut s, "Stroke", 1400.);
        let scene = Scene::new(&s.model);
        let cam = north();
        let look = Look::of_3d(&s.model);
        let (x, y, _) = cam.project([2500., 1400., 1400.]);
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y + 4.)), Some(line));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x - 30., y - 4.)), Some(line));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y + 10.)), None);
        assert_eq!(scene.line_at(&s.model, &cam, (x, y + 4.), 2., &look, None), None, "within the reach given only");
        let near = scene.pointer_candidates(&cam, (x, y + 4.), 6., &look);
        assert_eq!(near.iter().map(|c| (c.key(), c.kind)).collect::<Vec<_>>(), [((line, None), PointerKind::Line)]);
        assert!((near[0].off - 4.).abs() < 0.6, "{} px off", near[0].off);
    }

    #[test]
    fn of_two_model_lines_near_the_pointer_the_nearer_on_screen_is_picked() {
        let mut s = Session::new();
        let low = line_at_height(&mut s, "Low", 1400.);
        // Six pixels above it on the screen.
        let high = line_at_height(&mut s, "High", 1460.);
        let scene = Scene::new(&s.model);
        let cam = north();
        let look = Look::of_3d(&s.model);
        let (x, y, _) = cam.project([2500., 1400., 1400.]);
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y - 2.)), Some(low));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y - 4.)), Some(high));
        let ids: Vec<_> = scene.pointer_candidates(&cam, (x, y - 2.), 6., &look).into_iter().map(|c| c.owner).collect();
        assert_eq!(ids, [low, high]);
    }

    #[test]
    fn a_model_line_near_the_pointer_wins_over_the_wall_behind_it_but_not_through_the_wall_in_front() {
        let mut s = Session::new();
        let line = line_at_height(&mut s, "Stroke", 1400.);
        let behind = s.execute("wall", &json!({"points": [[0, 3000], [5000, 3000]]})).unwrap()["ids"][0].as_u64().unwrap();
        let cam = north();
        let (x, y, _) = cam.project([2500., 1400., 1400.]);
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        assert_eq!(scene.render_in(&cam, &[], &look).pick(x, y + 4.), Some(behind));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y + 4.)), Some(line));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y + 10.)), Some(behind));

        let front = s.execute("wall", &json!({"points": [[0, 200], [5000, 200]]})).unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        assert_eq!(click(&s.model, &scene, &cam, &look, (x, y + 4.)), Some(front));
        assert_eq!(scene.line_at(&s.model, &cam, (x, y + 4.), 6., &look, None), None, "hidden by the wall in front of it");
    }

    #[test]
    fn an_edge_near_the_pointer_picks_its_element_beside_it_but_not_over_another_face_it_meets() {
        let mut s = Session::new();
        let wall = s.execute("wall", &json!({"points": [[0, 200], [2500, 200]]})).unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let cam = north();
        let look = Look::of_3d(&s.model);
        let (x, y, _) = cam.project([2500., 200., 1400.]);
        assert_eq!(scene.render_in(&cam, &[], &look).pick(x + 3., y), None);
        assert_eq!(click(&s.model, &scene, &cam, &look, (x + 3., y)), Some(wall));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x + 10., y)), None);

        // A wall meeting it end to end, flush: on its face by the joint, it's what is picked.
        let next = s.execute("wall", &json!({"points": [[2500, 200], [5000, 200]]})).unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        assert_eq!(click(&s.model, &scene, &cam, &look, (x + 3., y)), Some(next));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x - 3., y)), Some(wall));
    }

    #[test]
    fn tab_reaches_a_model_line_near_the_pointer() {
        let mut s = Session::new();
        let line = line_at_height(&mut s, "Stroke", 1400.);
        let behind = s.execute("wall", &json!({"points": [[1000, 3000], [4500, 3000]]})).unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let cam = north();
        let look = Look::of_3d(&s.model);
        let (x, y, _) = cam.project([2500., 1400., 1400.]);
        let tab = |at| scene.pick_all(&cam, at, &look, None, &[], 6., &Detail::default()).into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(tab((x, y + 4.)), [line, behind]);
        assert_eq!(tab((x, y + 10.)), [behind]);
        // Beside a wall's end, its edge.
        let (ex, ey, _) = cam.project([1000., 3000., 1400.]);
        assert_eq!(tab((ex - 3., ey)), [behind]);
        assert!(tab((ex - 10., ey)).is_empty());
    }

    #[test]
    fn a_sections_picture_picks_a_line_near_the_pointer_where_it_shows_nothing() {
        let mut s = Session::new();
        let line = line_at_height(&mut s, "Stroke", 1400.);
        let section =
            s.execute("section", &json!({"start": [0, -400], "end": [5000, -400], "depth": 3200})).unwrap()["id"].as_u64().unwrap();
        let view = View { width: 400, height: 320, cx: 2500., cy: 1400., scale: 0.1, angle: 0. };
        let image = crate::render::section_picture(&s.model, section, view, &[]).unwrap();
        let (x, _) = view.px(P2(2500., 1400.));
        let x = f64::from(x);
        let y = (0..320).map(f64::from).find(|&y| image.pick(x, y + 0.5) == Some(line)).expect("the line is drawn") + 0.5;
        assert_eq!(image.pick(x, y + 4.), None);
        assert_eq!(image.pick_within(x, y + 4., 6.), Some(line));
        assert_eq!(image.pick_within(x, y - 4., 6.), Some(line));
        assert_eq!(image.pick_within(x, y + 10., 6.), None);
    }

    /// What a click takes at every pixel of row `y` from `x0` to `x1` where the picture shows `shown`.
    fn taken_along(m: &Model, scene: &Scene, cam: &Camera, look: &Look, y: f64, (x0, x1): (f64, f64), shown: Id) -> Vec<Id> {
        let image = scene.render_in(cam, &[], look);
        (0..=(x1 - x0) as usize)
            .map(|i| (x0 + i as f64, y))
            .filter(|at| image.pick(at.0, at.1) == Some(shown))
            .filter_map(|at| click(m, scene, cam, look, at))
            .collect()
    }

    #[test]
    fn a_window_is_taken_everywhere_it_shows_though_its_walls_opening_stands_in_front_of_it() {
        let mut s = Session::new();
        let wall = s.execute("wall", &json!({"points": [[0, 0], [5000, 0]]})).unwrap()["ids"][0].as_u64().unwrap();
        let window = s.execute("window", &json!({"at": [2500, 0]})).unwrap()["id"].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let cam = Camera { target: [2500., 0., 1600.], ..north() };
        let look = Look::of_3d(&s.model);
        let (x, y, _) = cam.project([2500., 0., 1600.]);
        let taken = taken_along(&s.model, &scene, &cam, &look, y, (x - 100., x + 100.), window);
        assert!(taken.len() > 60, "the window shows across the row: {}", taken.len());
        assert!(taken.iter().all(|id| *id == window), "beside its opening's rim too: {taken:?}, the wall {wall}");

        // A wall that is not its host, standing in front of half of it: its end is taken from beside it, over the window.
        let front = s.execute("wall", &json!({"points": [[0, -1500], [2500, -1500]]})).unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        let taken = taken_along(&s.model, &scene, &cam, &look, y, (x, x + 20.), window);
        assert_eq!(taken.first(), Some(&front), "{taken:?}");
        assert_eq!(taken.last(), Some(&window), "{taken:?}");
    }

    /// A component whose family is one model line, 2 m up from its point at `at`.
    fn upright_line(s: &mut Session, at: [f64; 2]) -> Id {
        let line = json!({"start": [0, 0, 0], "end": [0, 0, 2000], "host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()}});
        s.execute("family", &json!({"name": "Stroke", "category": "generic", "types": {"A": {}}, "model_lines": [line]})).unwrap();
        s.execute("component", &json!({"family": "Stroke", "at": at})).unwrap()["id"].as_u64().unwrap()
    }

    #[test]
    fn a_model_line_on_a_face_seen_aslant_is_picked_as_far_on_either_side() {
        let mut s = Session::new();
        s.execute("type", &json!({"category": "wall", "name": "Plain", "thickness": 200})).unwrap();
        let made = s.execute("wall", &json!({"points": [[0, 100], [5000, 100]], "type": "Plain"}));
        let wall = made.unwrap()["ids"][0].as_u64().unwrap();
        let line = upright_line(&mut s, [2500., 0.]);
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        for azimuth in [-45., -135.] {
            let cam = Camera { azimuth, elevation: 20., target: [2500., 0., 1000.], ..north() };
            let (x, y, _) = cam.project([2500., 0., 1000.]);
            for dx in [-4., 4.] {
                assert_eq!(scene.render_in(&cam, &[], &look).pick(x + dx, y), Some(wall));
                assert_eq!(click(&s.model, &scene, &cam, &look, (x + dx, y)), Some(line), "{dx} px beside it from {azimuth}");
            }
            assert_eq!(click(&s.model, &scene, &cam, &look, (x + 10., y)), Some(wall), "beyond the reach from {azimuth}");
        }
    }

    #[test]
    fn a_model_line_on_a_wall_behind_is_not_picked_from_over_what_stands_in_front_of_that_wall() {
        let mut s = Session::new();
        s.execute("type", &json!({"category": "wall", "name": "Plain", "thickness": 200})).unwrap();
        s.execute("wall", &json!({"points": [[0, 100], [5000, 100]], "type": "Plain"})).unwrap();
        let line = upright_line(&mut s, [2500., 0.]);
        let made = s.execute("wall", &json!({"points": [[0, -1500], [2470, -1500]], "type": "Plain"}));
        let front = made.unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let look = Look::of_3d(&s.model);
        let cam = Camera { target: [2500., 0., 1000.], ..north() };
        // The front wall's end is 3 px from the line: over the wall the wall, though the line is seen beside it.
        let (x, y, _) = cam.project([2500., 0., 1000.]);
        assert!(scene.pointer_candidates(&cam, (x - 5., y), 6., &look).iter().any(|c| c.owner == line));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x - 5., y)), Some(front));
        assert_eq!(click(&s.model, &scene, &cam, &look, (x + 4., y)), Some(line));
    }

    #[test]
    fn a_sections_picture_picks_an_elements_outline_as_far_on_every_side_of_it() {
        let mut s = Session::new();
        let wall = s.execute("wall", &json!({"points": [[1500, 1400], [3500, 1400]], "height": 1500})).unwrap()["ids"][0].as_u64().unwrap();
        let section =
            s.execute("section", &json!({"start": [0, -400], "end": [5000, -400], "depth": 3200})).unwrap()["id"].as_u64().unwrap();
        let view = View { width: 400, height: 320, cx: 2500., cy: 750., scale: 0.1, angle: 0. };
        let image = crate::render::section_picture(&s.model, section, view, &[]).unwrap();
        let corner = |x: f64, z: f64| view.px(P2(x, z));
        let ((left, top), (right, bottom)) = (corner(1500., 1500.), corner(3500., 0.));
        let (x, y) = view.px(P2(2500., 750.));
        let mut wrong = Vec::new();
        for (dx, dy, side) in [(0., -1., (x, top)), (0., 1., (x, bottom)), (-1., 0., (left, y)), (1., 0., (right, y))] {
            let at = |off: f64| (f64::from(side.0) + dx * off, f64::from(side.1) + dy * off);
            let (near, far) = (at(4.), at(9.));
            assert_eq!(image.pick(near.0, near.1), None);
            if (image.pick_within(near.0, near.1, 6.), image.pick_within(far.0, far.1, 6.)) != (Some(wall), None) {
                wrong.push((dx, dy));
            }
        }
        assert!(wrong.is_empty(), "4 px off it and not 9, across and down: {wrong:?}");
    }

    #[test]
    fn an_orbit_ray_reaches_a_model_line_behind_a_wall_and_respects_the_view() {
        let mut s = Session::new();
        let line = line_only_component(&mut s);
        let wall = s.execute("wall", &json!({"points": [[0, 200], [5000, 200]]})).unwrap()["ids"][0].as_u64().unwrap();
        let scene = Scene::new(&s.model);
        let cam = Camera {
            azimuth: -90.,
            elevation: 0.,
            scale: 0.1,
            target: [2500., 1400., 1400.],
            width: 400,
            height: 320,
            lens: None,
            oblique: None,
        };
        let (x, y, _) = cam.project([2500., 1400., 1400.]);
        let pick = |look: &Look, at| scene.pick_all(&cam, at, look, None, &[], 4., &Detail::default());
        let look = Look::of_3d(&s.model);
        let hits = pick(&look, (x, y));
        assert_eq!(hits.iter().map(|hit| hit.id).collect::<Vec<_>>(), [wall, line]);
        assert_eq!(hits[1].edges.len(), 1);
        let boxed = look.with_section_box(Some(([0., 0., 200.], [5000., 900., 2500.])));
        assert!(pick(&boxed, (x, y)).iter().all(|hit| hit.id != line));

        s.execute("visual_style", &json!({"style": "wireframe"})).unwrap();
        assert!(pick(&Look::of_3d(&s.model), (x, y + 2.)).iter().any(|hit| hit.id == line));
        s.execute("graphics", &json!({"view": "{3D}", "hide": ["generic"]})).unwrap();
        assert!(pick(&Look::of_3d(&s.model), (x, y)).iter().all(|hit| hit.id != line));
    }

    #[test]
    fn a_section_ray_finds_a_line_only_owner_within_its_view_range() {
        let mut s = Session::new();
        let line = line_only_component(&mut s);
        let mut section = |depth| {
            s.execute("section", &json!({"start": [0, -400], "end": [5000, -400], "depth": depth})).unwrap()["id"].as_u64().unwrap()
        };
        let visible = section(3200);
        let clipped = section(1200);
        let view = View { width: 400, height: 320, cx: 2500., cy: 1400., scale: 0.1, angle: 0. };
        let (x, y) = view.px(P2(2500., 1400.));
        let query = |m: &Model, section| section_pick_all(m, &SectionWork::new_deferred(m), section, view, (x.into(), y.into()));
        let hits = query(&s.model, visible);
        assert!(hits.iter().any(|hit| hit.id == line && hit.edges.len() == 1));
        assert!(query(&s.model, clipped).iter().all(|hit| hit.id != line));

        let m = s.model_mut();
        let guid = m.guid(line);
        let Some(Element::Section(sec)) = m.elements.get_mut(visible) else { panic!("section") };
        sec.graphics.elements.entry(guid).or_default().hidden = true;
        assert!(query(m, visible).iter().all(|hit| hit.id != line));
    }

    #[test]
    fn a_perspective_section_box_admits_only_the_owners_at_the_projected_world_point() {
        let mut s = Session::new();
        let mut wall = |x| s.execute("wall", &json!({"points":[[x,-1600],[x,1600]]})).unwrap()["ids"][0].as_u64().unwrap();
        let near = wall(900);
        let far = wall(300);
        let clipped = wall(1500);
        let scene = Scene::new(&s.model);
        let cam = Camera::at([2000., 0., 1450.], [0., 0., 1450.], 50., 400, 320);
        let look = Look::default().with_section_box(Some(([-100., -500., 1000.], [1150., 500., 2000.])));
        let (x, y, _) = cam.project([900., 110., 1480.]);
        let ids: Vec<_> = scene.pick_all(&cam, (x, y), &look, None, &[], 4., &Detail::default()).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, [near, far], "wall {clipped} is outside the displayed box");
    }

    #[test]
    fn scope_box_marks_are_not_picked_in_wireframe() {
        let mut scene = Scene::bare(Vec::new());
        scene.boxes = vec![(84, vec![[[-200., 0., 0.], [200., 0., 0.]]])];
        let cam = Camera { azimuth: -90., elevation: 0., scale: 0.5, target: [0.; 3], width: 400, height: 320, lens: None, oblique: None };
        let visible = Look::default();
        let image = scene.render_in(&cam, &[], &visible);
        let at = (0..cam.width).map(|x| (f64::from(x), 160.)).find(|&(x, y)| image.pick(x, y) == Some(84)).unwrap();
        let hits = |look: &Look| scene.pick_all(&cam, at, look, None, &[], 4., &Detail::default());
        assert!(hits(&visible).iter().any(|c| c.id == 84));
        let mut session = Session::new();
        session.execute("visual_style", &json!({"style": "wireframe"})).unwrap();
        assert!(hits(&Look::of_3d(&session.model)).is_empty());
    }

    #[test]
    fn the_ray_uses_the_level_head_at_the_clipped_corner_and_filled_cap_under_the_pixel() {
        let mut scene = Scene::bare(Vec::new());
        scene.levels = vec![(71, "Ground".into(), [[-5000., -5000., 0.], [5000., -5000., 0.], [5000., 5000., 0.], [-5000., 5000., 0.]])];
        let mut cam = Camera::at([5000., -6000., 4500.], [0., 0., 0.], 50., 800, 600);
        cam.lens = None;
        cam.scale = 0.5;
        let bx = ([-300., -200., -100.], [300., 200., 300.]);
        let look = Look::default().with_section_box(Some(bx));
        let marks = level_marks(&levels_in(&scene.levels, bx), &cam, head_unit(&scene.levels), &|_| Some((EDGE, false)));
        let head = marks[0].head.map(|p| cam.project(p));
        let (x, y) = ((head[0].0 + head[2].0) / 2., (head[0].1 + head[2].1) / 2.);
        assert!(scene.pick_all(&cam, (x, y), &look, None, &[], 4., &Detail::default()).iter().any(|c| c.id == 71));
        let tri = [[-100., -150., 300.], [200., -150., 300.], [100., 150., 300.]];
        let caps = Caps {
            tris: vec![CapTri { p: tri, owner: 89, color: EDGE, normal: [0., 0., 1.], cap: 1 }],
            lines: vec![([tri[0], tri[1]], EDGE, 89)],
        };
        let (x, y, _) = cam.project([80., 0., 300.]);
        let hit = scene.pick_all(&cam, (x, y), &look, Some(&caps), &[], 4., &Detail::default()).into_iter().find(|c| c.id == 89).unwrap();
        assert_eq!(hit.edges.len(), 1);
        assert!(scene.pick_all(&cam, (x, y), &look, None, &[], 4., &Detail::default()).iter().all(|c| c.id != 89));
    }

    #[test]
    fn a_section_ray_orders_the_walls_in_range_and_skips_hidden_and_clipped_owners() {
        let mut s = Session::new();
        let wall = |s: &mut Session, y| s.execute("wall", &json!({"points":[[0,y],[5000,y]]})).unwrap()["ids"][0].as_u64().unwrap();
        // Create the distant wall first, to distinguish depth order from element order.
        let far = wall(&mut s, 1400);
        let near = wall(&mut s, 200);
        let beyond = wall(&mut s, 4200);
        let before = wall(&mut s, -1500);
        let section = s.execute("section", &json!({"start":[0,-400],"end":[5000,-400],"depth":3200})).unwrap()["id"].as_u64().unwrap();
        let view = View { width: 400, height: 320, cx: 2500., cy: 1400., scale: 0.1, angle: 0. };
        let (x, y) = view.px(P2(2500., 1400.));
        let query = |m: &Model, work: &SectionWork| {
            section_pick_all(m, work, section, view, (x.into(), y.into())).into_iter().map(|c| c.id).collect::<Vec<_>>()
        };
        let work = SectionWork::new_deferred(&s.model);
        assert_eq!(query(&s.model, &work), [near, far], "walls {before} and {beyond} lie outside the cut range");
        let m = s.model_mut();
        let guid = m.guid(near);
        let Some(Element::Section(sec)) = m.elements.get_mut(section) else { panic!("section") };
        sec.graphics.elements.entry(guid).or_default().hidden = true;
        assert_eq!(query(m, &SectionWork::new_deferred(m)), [far]);
    }
}
