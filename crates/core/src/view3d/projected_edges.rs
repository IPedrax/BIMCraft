//! Project visibility-buffer boundaries into image-grid polylines.
use std::cmp::Ordering;

// Bound the edge and path storage even on very noisy crops. Return no partial trace.
const MAX_EDGES: usize = 1_000_000;

#[derive(Clone, Copy)]
pub(super) enum Sample {
    Empty,
    Scan,
    Surface {
        plane: u32,
        triangle: u32,
        depth: f64,
    },
    /// A surface that draws its own outline (a section box's cap), no nearer than `depth`: only what stands in front of it has
    /// an edge here.
    Outlined {
        depth: f64,
    },
}
#[derive(Debug)]
pub(crate) struct Path<K> {
    pub(crate) points: Vec<[u32; 2]>,
    pub(crate) key: K,
    pub(crate) closed: bool,
    /// The two triangles each of its segments runs between, at the segment's middle: the one in front, whose key it has, and
    /// the other, if any.
    pub(super) between: Vec<(u32, Option<u32>)>,
}
#[derive(Debug)]
pub(crate) struct TraceError;
struct Edge<K> {
    ends: [[u32; 2]; 2],
    planes: (Option<u32>, Option<u32>),
    between: (u32, Option<u32>),
    key: K,
}

pub(super) fn trace<K: Clone + PartialEq>(
    size: (u32, u32),
    sample: impl Fn(usize) -> Sample,
    style_key: impl Fn(u32) -> K,
) -> Result<Vec<Path<K>>, TraceError> {
    trace_by(size, sample, |triangle, _| style_key(triangle))
}

/// [`trace`], each edge's key by the triangle in front and how near it and what is behind it are there (none: nothing is).
pub(super) fn trace_by<K: Clone + PartialEq>(
    size: (u32, u32),
    sample: impl Fn(usize) -> Sample,
    style_key: impl Fn(u32, (f64, Option<f64>)) -> K,
) -> Result<Vec<Path<K>>, TraceError> {
    let (width, height) = size;
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    if u64::from(width) * u64::from(height) > u64::from(super::MAX_SIDE).pow(2) {
        return Err(TraceError);
    }
    let mut edges = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let index = y as usize * width as usize + x as usize;
            let current = sample(index);
            for (dx, dy, ends) in [(1, 0, [[x + 1, y], [x + 1, y + 1]]), (0, 1, [[x, y + 1], [x + 1, y + 1]])] {
                if x + dx >= width || y + dy >= height {
                    continue;
                }
                let neighbor = sample(index + dy as usize * width as usize + dx as usize);
                let (current_plane, neighbor_plane) = (plane(current), plane(neighbor));
                if current_plane == neighbor_plane || matches!(current, Sample::Scan) || matches!(neighbor, Sample::Scan) {
                    continue;
                }
                let (between, depths) = match (current, neighbor) {
                    (
                        Sample::Surface { triangle, depth, plane },
                        Sample::Surface { triangle: other_triangle, depth: other_depth, plane: other_plane },
                    ) => {
                        // NaN is farther than any numeric depth. Equal depths use the lower plane ID.
                        match depth.partial_cmp(&other_depth).unwrap_or_else(|| other_depth.is_nan().cmp(&depth.is_nan())) {
                            Ordering::Greater => ((triangle, Some(other_triangle)), (depth, Some(other_depth))),
                            Ordering::Equal if plane < other_plane => ((triangle, Some(other_triangle)), (depth, Some(other_depth))),
                            _ => ((other_triangle, Some(triangle)), (other_depth, Some(depth))),
                        }
                    }
                    (Sample::Surface { triangle, depth, .. }, Sample::Outlined { depth: behind })
                    | (Sample::Outlined { depth: behind }, Sample::Surface { triangle, depth, .. }) => {
                        if depth.is_nan() || depth <= behind {
                            continue;
                        }
                        ((triangle, None), (depth, Some(behind)))
                    }
                    (Sample::Surface { triangle, depth, .. }, _) | (_, Sample::Surface { triangle, depth, .. }) => {
                        ((triangle, None), (depth, None))
                    }
                    _ => continue,
                };
                if edges.len() == MAX_EDGES {
                    return Err(TraceError);
                }
                let planes = (current_plane.min(neighbor_plane), current_plane.max(neighbor_plane));
                edges.push(Edge { ends, planes, between, key: style_key(between.0, depths) });
            }
        }
    }
    if edges.is_empty() {
        return Ok(Vec::new());
    }
    let stride = (width as usize).checked_add(1).ok_or(TraceError)?;
    let rows = (height as usize).checked_add(1).ok_or(TraceError)?;
    let vertex_count = stride.checked_mul(rows).ok_or(TraceError)?;
    let vertex_index = |[x, y]: [u32; 2]| y as usize * stride + x as usize;
    // One-based edge IDs. Zero means absent; a third incident edge sets the second slot to JUNCTION.
    const JUNCTION: u32 = u32::MAX;
    let mut vertices = Vec::new();
    vertices.try_reserve_exact(vertex_count).map_err(|_| TraceError)?;
    vertices.resize(vertex_count, [0; 2]);
    for (index, edge) in edges.iter().enumerate() {
        let edge_id = index as u32 + 1;
        for vertex in edge.ends {
            let incident = &mut vertices[vertex_index(vertex)];
            match *incident {
                [0, _] => incident[0] = edge_id,
                [_, 0] => incident[1] = edge_id,
                _ => incident[1] = JUNCTION,
            }
        }
    }
    let continuation = |vertex, incoming: usize| {
        let [first, second] = vertices[vertex_index(vertex)];
        if second == 0 || second == JUNCTION {
            return None;
        }
        let (first, second) = (first as usize - 1, second as usize - 1);
        let next = if first == incoming { second } else { first };
        (edges[incoming].planes == edges[next].planes && edges[incoming].key == edges[next].key).then_some(next)
    };
    let mut used = vec![false; edges.len()];
    let mut paths = Vec::new();
    // Open chains first; remaining edges are rings.
    for ring in [false, true] {
        for (index, edge) in edges.iter().enumerate() {
            if used[index] {
                continue;
            }
            let [first, second] = edge.ends;
            let start = if ring || continuation(first, index).is_none() {
                first
            } else if continuation(second, index).is_none() {
                second
            } else {
                continue;
            };
            let mut points = vec![start];
            let mut along = Vec::new();
            let mut current = start;
            let mut edge_index = index;
            loop {
                used[edge_index] = true;
                along.push(edges[edge_index].between);
                let [first, second] = edges[edge_index].ends;
                current = if first == current { second } else { first };
                points.push(current);
                if current == start {
                    break;
                }
                match continuation(current, edge_index) {
                    Some(next) if !used[next] => edge_index = next,
                    _ => break,
                }
            }
            let closed = current == start;
            // A ring's places are counted on from its first, past its end.
            let kept = simplified(&points, closed);
            let place = |i: usize| if closed { i % along.len() } else { i };
            let between = kept.windows(2).filter_map(|w| along.get(place(w[0].midpoint(w[1]))).copied()).collect();
            let points = kept.iter().map(|&i| points[place(i)]).collect();
            paths.push(Path { points, key: edge.key.clone(), closed, between });
        }
    }
    Ok(paths)
}
fn plane(sample: Sample) -> Option<u32> {
    match sample {
        Sample::Surface { plane, .. } => Some(plane),
        _ => None,
    }
}
/// Pin sustained turns, not each step of a raster diagonal. A sharp turn lights up a short run of nearby vertices.
fn corners(points: &[[u32; 2]], closed: bool) -> Vec<usize> {
    const WINDOW: isize = 8;
    let n = points.len() - usize::from(closed);
    let at = |i: usize, d: isize| {
        let j = if closed { (i as isize + d).rem_euclid(n as isize) as usize } else { i.saturating_add_signed(d).min(n - 1) };
        points[j].map(f64::from)
    };
    let arms = |i, w: isize| {
        let ([ax, ay], [bx, by], [cx, cy]) = (at(i, -w), at(i, 0), at(i, w));
        (bx - ax, by - ay, cx - bx, cy - by)
    };
    let sustained_turn = |i: usize| {
        let supported = closed || i.min(n - 1 - i) >= WINDOW as usize / 2;
        let (u, v, x, y) = arms(i, WINDOW);
        supported && u * x + v * y < 0.82 * u.hypot(v) * x.hypot(y)
    };
    let exact = |i| {
        let (a, b, c, d) = arms(i, 1);
        if a * d == b * c {
            return false;
        }
        let (u, v, x, y) = arms(i, 2);
        let (l, m, r, s) = arms(i, WINDOW);
        let long = (WINDOW * WINDOW) as f64;
        // A lone long arm can be a shallow staircase's tread, not a corner.
        (u * u + v * v == 4.0 && x * x + y * y == 4.0) || ((l * l + m * m == long || r * r + s * s == long) && sustained_turn(i))
    };
    let bends = |i| sustained_turn(i) || exact(i);
    let Some(start) = (0..n).find(|&i| !closed || (0..3).all(|j| !bends((i + j) % n))) else { return Vec::new() };
    let candidates: Vec<_> = (start..start + n).filter(|i| bends(i % n)).collect();
    let mut pins = Vec::new();
    for group in candidates.chunk_by(|a, b| b - a <= 2) {
        let before = pins.len();
        // Prefer exact grid corners where sustained cardinal runs meet, even on short sides.
        pins.extend(group.iter().map(|&j| j % n).filter(|&j| exact(j)));
        if pins.len() == before {
            pins.push(group[group.len() / 2] % n);
        }
    }
    pins.sort_unstable();
    pins
}
/// The places in `points` of those that keep every edge within a pixel; a ring's from its first pinned corner, counted on past
/// its end.
fn simplified(points: &[[u32; 2]], closed: bool) -> Vec<usize> {
    fn arc(points: &[[u32; 2]], (from, to): (usize, usize), out: &mut Vec<usize>, force_split: bool) {
        let mut pending = vec![(from, to, force_split)];
        while let Some((start, end, force_split)) = pending.pop() {
            // Doubled coordinates keep the edge midpoints exact without rounding the output corners.
            let [ax, ay] = points[start].map(|coord| 2.0 * f64::from(coord));
            let [bx, by] = points[end].map(|coord| 2.0 * f64::from(coord));
            let (dx, dy) = (bx - ax, by - ay);
            let length_squared = dx * dx + dy * dy;
            let mut farthest = (start, -1.0);
            for (index, unit_edge) in points[start..=end].windows(2).enumerate() {
                let midpoint = |axis| (u64::from(unit_edge[0][axis]) + u64::from(unit_edge[1][axis])) as f64;
                let (x, y) = (midpoint(0) - ax, midpoint(1) - ay);
                let along = if length_squared == 0.0 { 0.0 } else { ((x * dx + y * dy) / length_squared).clamp(0.0, 1.0) };
                let (rx, ry) = (x - along * dx, y - along * dy);
                let distance_squared = rx * rx + ry * ry;
                if distance_squared > farthest.1 {
                    farthest = (start + index, distance_squared);
                }
            }
            if end > start + 1 && (force_split || farthest.1 > 4.0) {
                // Split at an interior corner next to the farthest midpoint. Neither arc drops an edge.
                let split = (farthest.0 + 1).min(end - 1);
                pending.push((split, end, false));
                pending.push((start, split, false));
            } else {
                out.push(end);
            }
        }
    }
    let mut cuts = corners(points, closed);
    let mut first = 0;
    let ring: Vec<_>;
    let points = if closed {
        let n = points.len() - 1;
        let anchor = cuts.first().copied().unwrap_or(0);
        first = anchor;
        ring = points[anchor..n].iter().chain(&points[..=anchor]).copied().collect();
        cuts.iter_mut().for_each(|i| *i -= anchor);
        if cuts.len() < 2 {
            cuts = vec![0, n / 2];
        }
        &ring
    } else {
        cuts.insert(0, 0);
        points
    };
    // With only two ring anchors, do not let the two arcs collapse to a backtracking chord.
    let force = closed && cuts.len() == 2;
    cuts.push(points.len() - 1);
    let mut out = vec![0];
    for pair in cuts.windows(2) {
        arc(points, (pair[0], pair[1]), &mut out, force);
    }
    out.iter_mut().for_each(|i| *i += first);
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn simplify(points: &[[u32; 2]], closed: bool) -> Vec<[u32; 2]> {
        simplified(points, closed).into_iter().map(|i| points[if closed { i % (points.len() - 1) } else { i }]).collect()
    }
    fn surface(plane: u32, triangle: u32, depth: f64) -> Sample {
        Sample::Surface { plane, triangle, depth }
    }
    fn run(w: u32, h: u32, f: impl Fn(u32, u32) -> Sample) -> Vec<Path<u32>> {
        trace((w, h), |k| f(k as u32 % w, k as u32 / w), |t| t).unwrap()
    }
    // Derive expected boundary coordinates from the fixture, not from the traced paths.
    fn boundary_midpoints(w: u32, h: u32, filled: impl Fn(u32, u32) -> bool) -> Vec<[u32; 2]> {
        let mut midpoints = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if x + 1 < w && filled(x, y) != filled(x + 1, y) {
                    midpoints.push([2 * x + 2, 2 * y + 1]);
                }
                if y + 1 < h && filled(x, y) != filled(x, y + 1) {
                    midpoints.push([2 * x + 1, 2 * y + 2]);
                }
            }
        }
        midpoints
    }
    fn assert_within_pixel(path: &Path<u32>, midpoints: Vec<[u32; 2]>) {
        assert!(!midpoints.is_empty());
        for midpoint in midpoints {
            let [x, y] = midpoint.map(|coord| f64::from(coord) / 2.0);
            assert!(
                path.points.windows(2).any(|segment| {
                    let [ax, ay] = segment[0].map(f64::from);
                    let [bx, by] = segment[1].map(f64::from);
                    let length = (bx - ax).hypot(by - ay);
                    let (ux, uy) = ((bx - ax) / length, (by - ay) / length);
                    let along = ((x - ax) * ux + (y - ay) * uy).clamp(0.0, length);
                    (x - ax - along * ux).hypot(y - ay - along * uy) <= 1.0 + 1e-9
                }),
                "boundary midpoint ({x}, {y}) is farther than one pixel from the path"
            );
        }
    }
    #[test]
    fn slope() {
        for (rise, run_length) in [(1, 1), (2, 3), (3, 5), (5, 7), (7, 10), (1, 8), (1, 12), (1, 20), (1, 50)] {
            let filled = |x, y| x * rise < y * run_length;
            let width = if rise == 1 && run_length > 1 { 400 } else { 200 };
            let paths = run(width, 200, |x, y| if filled(x, y) { surface(1, 1, 1.0) } else { Sample::Empty });
            assert_eq!(paths.len(), 1);
            assert!(!paths[0].closed);
            assert_eq!(paths[0].points.len(), 2, "slope {rise}:{run_length}");
            assert_within_pixel(&paths[0], boundary_midpoints(width, 200, filled));
        }
    }
    #[test]
    fn elbow_cannot_be_shortcut_at_one_pixel() {
        let filled = |x, y| x >= 2 && y >= 2;
        let paths = run(4, 4, |x, y| if filled(x, y) { surface(1, 1, 1.0) } else { Sample::Empty });
        assert_eq!(paths.len(), 1);
        assert_within_pixel(&paths[0], boundary_midpoints(4, 4, filled));
    }
    #[test]
    fn rectangle_keeps_only_its_four_corners() {
        // Start along a side, not at one of the true corners.
        let ring: Vec<_> = (24..61)
            .map(|x| [x, 11])
            .chain((11..39).map(|y| [61, y]))
            .chain((5..=61).rev().map(|x| [x, 39]))
            .chain((12..=39).rev().map(|y| [4, y]))
            .chain((4..=24).map(|x| [x, 11]))
            .collect();
        let mut corners = simplify(&ring, true);
        assert_eq!(corners.pop(), corners.first().copied());
        corners.sort_unstable();
        assert_eq!(corners, [[4, 11], [4, 39], [61, 11], [61, 39]]);
    }
    #[test]
    fn chevron_keeps_its_apex() {
        let filled = |x, y| {
            let dx = f64::from(x) + 0.5 - 80.0;
            f64::from(y) + 0.5 >= 20.5 + (-dx * 0.5).max(dx * 2.0 / 3.0)
        };
        let paths = run(160, 85, |x, y| if filled(x, y) { surface(1, 1, 1.0) } else { Sample::Empty });
        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert!(!path.closed);
        assert_eq!(path.points.len(), 3, "{:?}", path.points);
        let [x, y] = path.points[1].map(f64::from);
        assert!((x - 80.0).hypot(y - 20.5) <= 1.0);
        assert_within_pixel(path, boundary_midpoints(160, 85, filled));
    }
    #[test]
    fn ring() {
        let filled = |x: u32, y: u32| (x as i32 - 12).pow(2) + (y as i32 - 12).pow(2) < 64;
        let paths = run(25, 25, |x, y| if filled(x, y) { surface(1, 1, 1.0) } else { Sample::Empty });
        assert_eq!(paths.len(), 1);
        assert!(paths[0].closed);
        assert!(paths[0].points.len() >= 4);
        assert_eq!(paths[0].points.first(), paths[0].points.last());
        assert_within_pixel(&paths[0], boundary_midpoints(25, 25, filled));
        for point in &paths[0].points {
            let radius = (f64::from(point[0]) - 12.5).hypot(f64::from(point[1]) - 12.5);
            assert!((radius - 8.0).abs() <= 1.0, "point {point:?}: radius {radius}");
        }
    }
    #[test]
    fn thin_ring() {
        let filled = |x, y| (1..63).contains(&x) && y == 1;
        let paths = run(64, 3, |x, y| if filled(x, y) { surface(1, 1, 1.0) } else { Sample::Empty });
        assert_eq!(paths.len(), 1);
        let path = &paths[0];
        assert!(path.closed);
        assert_eq!(path.points.first(), path.points.last());
        assert!((4..=7).contains(&path.points.len()), "thin ring: {:?}", path.points);
        assert_within_pixel(path, boundary_midpoints(64, 3, filled));
    }
    #[test]
    fn checkerboard_edges_covered_once() {
        let filled = |x, y| (x + y) % 2 == 0;
        let mut expected = boundary_midpoints(4, 3, filled);
        let mut actual = Vec::new();
        for path in run(4, 3, |x, y| if filled(x, y) { surface(1, 1, 1.0) } else { Sample::Empty }) {
            assert!(!path.closed);
            assert_eq!(path.points.len(), 2);
            let (start, end) = (path.points[0], path.points[1]);
            assert_eq!(start[0].abs_diff(end[0]) + start[1].abs_diff(end[1]), 1);
            actual.push([start[0] + end[0], start[1] + end[1]]);
        }
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected);
    }
    #[test]
    fn rejects_over_budget_traces() {
        assert!(trace((super::super::MAX_SIDE + 1, super::super::MAX_SIDE), |_| panic!("sampled oversized grid"), |t| t).is_err());
        assert!(trace((708, 708), |i| if (i / 708 + i % 708) % 2 == 0 { surface(1, 1, 1.0) } else { Sample::Empty }, |t| t).is_err());
    }
    #[test]
    fn junctions_and_styles() {
        let paths = run(2, 2, |x, y| if x == y { surface(1, 1, 1.0) } else { Sample::Empty });
        assert_eq!(paths.len(), 4);
        assert!(paths.iter().all(|p| p.points.len() == 2));
        let paths = trace((2, 2), |k| if k % 2 == 0 { surface(1, k as u32 / 2, 1.0) } else { Sample::Empty }, |t| (42, t)).unwrap();
        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0].key, paths[1].key);
        let paths = run(2, 2, |x, y| if x == 0 { surface(1, 1, 1.0) } else { surface(y + 2, 2, 0.0) });
        assert_eq!(paths.len(), 3);
    }
    #[test]
    fn depth_ties_and_nan() {
        for reverse in [false, true] {
            for (low_plane_depth, high_plane_depth, winner) in
                [(2.0, 2.0, 9), (f64::NAN, f64::NAN, 9), (f64::NAN, 2.0, 1), (2.0, f64::NAN, 9)]
            {
                let sample = |index| if (index == 0) == reverse { surface(1, 9, low_plane_depth) } else { surface(2, 1, high_plane_depth) };
                let paths = trace((2, 1), sample, f64::from).unwrap();
                assert_eq!(paths[0].key, f64::from(winner));
            }
        }
    }
    #[test]
    fn winner_and_skips() {
        for reverse in [false, true] {
            let paths = run(2, 1, |x, _| if (x == 0) == reverse { surface(1, 1, 10.0) } else { surface(2, 2, 1.0) });
            assert_eq!(paths[0].key, 1);
        }
        assert!(run(2, 1, |x, _| if x == 0 { Sample::Scan } else { surface(1, 1, 1.0) }).is_empty());
        assert!(run(2, 1, |x, _| surface(1, x, 1.0)).is_empty());
        assert!(run(1, 1, |_, _| surface(1, 1, 1.0)).is_empty());
    }
}
