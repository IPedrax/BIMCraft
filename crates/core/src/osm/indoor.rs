//! What OpenStreetMap maps inside buildings (Simple Indoor Tagging): rooms, corridors and areas (`indoor=room|corridor|area`, closed
//! ways and multipolygons), walls of their own (`indoor=wall`), columns (`indoor=column`), doors, passages and windows (nodes), and the storeys they are on (`level`, `repeat_on`).
//! And the lines a floor's plan is drawn with: neighbours' shared edges made one, cut where others meet them, joined where they run
//! on. No I/O and no model: `osm_floor_plans` projects it and makes the elements. What a file holds is hostile, as in [`super`].

use super::{LonLat, MAX_TAG, Options, Osm, Relation, Tags, clean, clip, entrance_of, join, text};
use crate::geom::{self, P2};

/// The most rooms, corridors, areas and walls one file may hold.
pub const MAX_SPACES: usize = 20_000;
/// The most storeys one thing is on.
pub const MAX_LEVELS: usize = 200;
/// The most corners one storey's lines may have together (they are compared with one another).
pub const MAX_CORNERS: usize = 6_000;
/// The farthest storey from the ground.
const FARTHEST: f64 = 200.0;
/// Corners this near are one, and a corner this near a line is on it, mm.
const SNAP: f64 = 20.0;
/// How far a corner may lie off a wall that runs on through it, mm.
const STRAIGHT: f64 = 5.0;
/// The shortest wall made, mm.
const SHORTEST: f64 = 50.0;

/// What a space is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Enclosed by walls.
    Room,
    /// Enclosed too, but open to the corridors and areas beside it.
    Corridor,
    /// With no walls of its own.
    Area,
    /// A wall of its own: its line is `outer`.
    Wall,
    /// Its outline, or for a node its place, is `outer`.
    Column,
}

/// Something mapped indoors, on one storey or more.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub osm_id: String,
    pub kind: Kind,
    /// The storeys it is on: 0 is the ground's.
    pub levels: Vec<f64>,
    /// Its outline, not closed; for a wall, its line.
    pub outer: Vec<LonLat>,
    pub holes: Vec<Vec<LonLat>>,
    pub name: String,
    /// Its number: `ref`.
    pub number: String,
    /// What `room` says, else `stairs`, `elevator`; empty if not told.
    pub usage: String,
    /// What signs call its storey, where they do not count as `level` does: `level:ref`.
    pub storey: String,
    /// How wide a column mapped as a node is, mm, if it says.
    pub width: Option<f64>,
}

/// A door inside, or on the outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Door {
    pub at: LonLat,
    /// Its storeys; none where the file does not say.
    pub levels: Vec<f64>,
    pub number: String,
    /// A way through with no door in it: `door=no`.
    pub passage: bool,
    pub entrance: super::Entrance,
}

/// A window in a wall, inside or outside: a node with `window`.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub osm_id: String,
    pub at: LonLat,
    /// Its storeys; the ground's where the file does not say.
    pub levels: Vec<f64>,
    pub number: String,
    /// mm, where it says: `window:width`, `window:height`, and `window:breast`, the sill over its storey's floor.
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub sill: Option<f64>,
    /// What its `window:shape` or `window:top:shape` says where it isn't a rectangle; else empty.
    pub shape: String,
}

/// What a file maps indoors.
#[derive(Clone, Debug, Default)]
pub struct Indoor {
    pub spaces: Vec<Space>,
    pub doors: Vec<Door>,
    pub windows: Vec<Window>,
    /// The names `indoor=level` outlines give storeys, each with its outline.
    pub storeys: Vec<Space>,
    pub skipped: Vec<super::Skipped>,
    /// How many say no storey, and are taken to be on the ground's.
    pub no_level: usize,
}

/// The storeys `level` or `repeat_on` names: `0`, `-1`, `0.5`, `0;1`, `0-3`, `-2--1`. What is no number is passed over.
pub fn levels(text: &str) -> Vec<f64> {
    let number = |t: &str| t.trim().parse::<f64>().ok().filter(|n| n.is_finite() && n.abs() <= FARTHEST);
    let mut out: Vec<f64> = Vec::new();
    for part in text.split([';', ',']) {
        let part = part.trim();
        if let Some(n) = number(part) {
            out.push(n);
            continue;
        }
        // A range: the dash that parts it is not the first character, which is a sign.
        let dash = part.char_indices().skip(1).find(|(_, c)| *c == '-').map(|(i, _)| i);
        let Some((from, to)) = dash.and_then(|i| Some((number(part.get(..i)?)?, number(part.get(i + 1..)?)?))) else { continue };
        let (from, to) = (from.min(to), from.max(to));
        out.extend((0..=MAX_LEVELS).map(|k| from + k as f64).take_while(|n| *n <= to));
    }
    // To a hundredth, and never a minus nought.
    out.iter_mut().for_each(|n| *n = (*n * 100.0).round() / 100.0 + 0.0);
    out.sort_by(f64::total_cmp);
    out.dedup();
    out.truncate(MAX_LEVELS);
    out
}

/// The storeys a thing's tags put it on.
fn storeys(tags: &Tags) -> Vec<f64> {
    let said = ["level", "repeat_on"].iter().filter_map(|k| tags.get(*k)).fold(String::new(), |all, t| format!("{all};{t}"));
    levels(&said)
}

/// Closed ways, without the first point again at the end.
type Rings = Vec<Vec<LonLat>>;

/// A multipolygon's outlines and holes.
fn rings(osm: &Osm, r: &Relation) -> Result<(Rings, Rings), String> {
    let (mut outers, mut inners) = (Vec::new(), Vec::new());
    for m in r.members.iter().filter(|m| m.kind == "way") {
        let points = if m.inline.is_empty() {
            osm.ways.get(&m.id).ok_or("a way of it is not in the file").map_err(String::from).and_then(|w| osm.points(w))?
        } else {
            m.inline.clone()
        };
        if points.iter().any(|q| !q.0.is_finite() || !q.1.is_finite()) {
            return Err("a corner of it is missing from the file or is not on the Earth".into());
        }
        if m.role == "inner" { inners.push(points) } else { outers.push(points) }
    }
    let outers = join(outers).0.iter().map(|r| clean(r)).collect::<Result<Vec<_>, _>>()?;
    if outers.is_empty() {
        return Err("its outer ways do not close into an outline".into());
    }
    Ok((outers, join(inners).0.iter().filter_map(|r| clean(r).ok()).collect()))
}

/// What `osm` maps indoors.
pub fn read(osm: &Osm, o: &Options) -> Indoor {
    let mut found = Indoor::default();
    let kind = |tags: &Tags| match tags.get("indoor").map(|v| v.trim()) {
        Some("room") => Some(Some(Kind::Room)),
        Some("corridor") => Some(Some(Kind::Corridor)),
        Some("area") => Some(Some(Kind::Area)),
        Some("wall") => Some(Some(Kind::Wall)),
        Some("column") => Some(Some(Kind::Column)),
        Some("level") => Some(None),
        _ => None,
    };
    let mut keep = |id: String, kind: Option<Kind>, tags: &Tags, shape: Result<(Vec<LonLat>, Vec<Vec<LonLat>>), String>| {
        let (outer, holes) = match shape {
            Ok(s) => s,
            Err(why) => return found.skipped.push(super::Skipped { osm_id: id, why }),
        };
        if o.bbox.is_some_and(|[s, w, n, e]| !outer.iter().any(|p| p.1 >= s && p.1 <= n && p.0 >= w && p.0 <= e)) {
            return;
        }
        if found.spaces.len() + found.storeys.len() >= MAX_SPACES {
            return found.skipped.push(super::Skipped { osm_id: id, why: format!("more than {MAX_SPACES} things are mapped indoors") });
        }
        let mut levels = storeys(tags);
        if levels.is_empty() {
            found.no_level += 1;
            levels.push(0.0);
        }
        let yes = |k: &str| tags.get(k).is_some_and(|v| !matches!(v.trim(), "" | "no"));
        let usage = match text(tags, &["room"]) {
            t if !t.is_empty() && t != "yes" => t,
            _ if yes("elevator") || tags.get("highway").map(String::as_str) == Some("elevator") => "elevator".into(),
            _ if yes("stairs") => "stairs".into(),
            _ => String::new(),
        };
        let space = Space {
            osm_id: id,
            kind: kind.unwrap_or(Kind::Area),
            levels,
            outer,
            holes,
            name: text(tags, &["name"]),
            number: text(tags, &["ref"]),
            usage: clip(&usage, MAX_TAG),
            storey: text(tags, &["level:ref"]),
            width: ["width", "diameter"].iter().find_map(|k| tags.get(*k)).and_then(|t| super::length(t)),
        };
        if kind.is_some() { found.spaces.push(space) } else { found.storeys.push(space) }
    };
    for (id, w) in &osm.ways {
        let Some(kind) = kind(&w.tags) else { continue };
        let shape = osm.points(w).and_then(|p| match kind {
            Some(Kind::Wall) if p.iter().any(|q| !q.0.is_finite() || !q.1.is_finite()) || p.len() < 2 => {
                Err("a corner of it is missing from the file or is not on the Earth".to_string())
            }
            Some(Kind::Wall) => Ok(p),
            _ => clean(&p),
        });
        keep(format!("way/{id}"), kind, &w.tags, shape.map(|p| (p, Vec::new())));
    }
    for (id, r) in osm.relations.iter().filter(|(_, r)| r.tags.get("type").map(String::as_str) == Some("multipolygon")) {
        let Some(kind) = kind(&r.tags) else { continue };
        let id = format!("relation/{id}");
        match rings(osm, r) {
            Ok((outers, holes)) => {
                for (n, outer) in outers.into_iter().enumerate() {
                    let own = holes.iter().filter(|h| h.first().is_some_and(|q| super::inside(&outer, *q))).cloned().collect();
                    let id = if n == 0 { id.clone() } else { format!("{id}#{}", n + 1) };
                    keep(id, kind, &r.tags, Ok((outer, own)));
                }
            }
            Err(why) => keep(id, kind, &r.tags, Err(why)),
        }
    }
    let column = |tags: &Tags| kind(tags) == Some(Some(Kind::Column));
    for (id, at, tags) in osm.entrances.iter().filter(|(.., tags)| column(tags)) {
        keep(format!("node/{id}"), Some(Kind::Column), tags, Ok((vec![*at], Vec::new())));
    }
    found.doors = osm
        .entrances
        .iter()
        .filter(|(.., tags)| !column(tags))
        .map(|(id, at, tags)| Door {
            at: *at,
            levels: storeys(tags),
            number: text(tags, &["ref"]),
            passage: tags.get("door").map(|d| d.trim()) == Some("no"),
            entrance: entrance_of(*id, *at, tags),
        })
        .collect();
    found.windows = osm
        .windows
        .iter()
        .map(|(id, at, tags)| {
            let size = |keys: &[&str], least: f64| {
                keys.iter().find_map(|k| super::length(tags.get(*k)?)).filter(|x| (least..=10_000.0).contains(x))
            };
            let levels = storeys(tags);
            let shape = ["window:shape", "window:top:shape"].iter().map(|k| text(tags, &[k]).to_lowercase());
            Window {
                osm_id: format!("node/{id}"),
                at: *at,
                levels: if levels.is_empty() { vec![0.0] } else { levels },
                number: text(tags, &["ref"]),
                width: size(&["window:width", "width"], 100.0),
                height: size(&["window:height", "height"], 100.0),
                sill: size(&["window:breast"], 0.0),
                shape: shape.into_iter().find(|t| !matches!(t.as_str(), "" | "rectangle" | "square")).unwrap_or_default(),
            }
        })
        .collect();
    found
}

/// The lines of a storey's plan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    /// Where a wall stands.
    pub walls: Vec<(P2, P2)>,
    /// Where a space ends with no wall.
    pub open: Vec<(P2, P2)>,
}

/// The lines of a storey: `walled` are the chains of points walls run along, `corridors` those of corridors, `open` those of
/// areas with no walls. An edge two spaces share is one line: a wall if a walled one has it, else open; and one a corridor has
/// to itself is a wall.
pub fn lines(walled: &[Vec<P2>], corridors: &[Vec<P2>], open: &[Vec<P2>]) -> Result<Lines, String> {
    let count: usize = walled.iter().chain(corridors).chain(open).map(Vec::len).sum();
    if count > MAX_CORNERS {
        return Err(format!("its plan has {count} corners, more than {MAX_CORNERS}"));
    }
    // The corners, each place once.
    let mut nodes: Vec<P2> = Vec::new();
    let mut chain = |points: &[P2]| -> Vec<usize> {
        points
            .iter()
            .map(|p| {
                nodes.iter().position(|q| q.dist(*p) <= SNAP).unwrap_or_else(|| {
                    nodes.push(*p);
                    nodes.len() - 1
                })
            })
            .collect()
    };
    let walled: Vec<Vec<usize>> = walled.iter().map(|c| chain(c)).collect();
    let corridors: Vec<Vec<usize>> = corridors.iter().map(|c| chain(c)).collect();
    let open: Vec<Vec<usize>> = open.iter().map(|c| chain(c)).collect();
    // Each edge, cut at the corners that lie on it.
    let cut = |chains: &[Vec<usize>]| -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (a, b) in chains.iter().flat_map(|c| c.windows(2)).filter_map(|w| Some((*w.first()?, *w.last()?))).filter(|(a, b)| a != b) {
            let (p, q) = (nodes[a], nodes[b]);
            let mut on: Vec<(f64, usize)> = (0..nodes.len())
                .filter(|n| *n != a && *n != b && geom::dist_to_segment(nodes[*n], p, q) <= SNAP)
                .map(|n| ((nodes[n] - p).dot((q - p).unit()), n))
                .collect();
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut from = a;
            for n in on.into_iter().map(|(_, n)| n).chain([b]) {
                out.push((from.min(n), from.max(n)));
                from = n;
            }
        }
        out.sort_unstable();
        out
    };
    let (mut walls, corridors, mut open) = (cut(&walled), cut(&corridors), cut(&open));
    walls.dedup();
    let shared = corridors.chunk_by(|a, b| a == b).filter_map(|same| Some((*same.first()?, same.len() > 1)));
    let (mut between, mut alone) = (Vec::new(), Vec::new());
    for (e, twice) in shared.filter(|(e, _)| walls.binary_search(e).is_err()) {
        if twice || open.binary_search(&e).is_ok() { between.push(e) } else { alone.push(e) }
    }
    open.retain(|e| walls.binary_search(e).is_err());
    open.extend(between);
    open.sort_unstable();
    open.dedup();
    walls.extend(alone);
    Ok(Lines { walls: straightened(&nodes, &walls), open: straightened(&nodes, &open) })
}

/// The edges joined where one runs straight on into the next, whatever else meets them there.
fn straightened(nodes: &[P2], edges: &[(usize, usize)]) -> Vec<(P2, P2)> {
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, (a, b)) in edges.iter().enumerate() {
        at[*a].push(i);
        at[*b].push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut out = Vec::new();
    for i in 0..edges.len() {
        if std::mem::replace(&mut used[i], true) {
            continue;
        }
        let mut run = std::collections::VecDeque::from([edges[i].0, edges[i].1]);
        for _ in 0..2 {
            // On from the last; then, the run turned round, from what was its first.
            while let (Some(&first), Some(&last)) = (run.front(), run.back()) {
                let dir = nodes[last] - nodes[first];
                let next = at[last].iter().copied().filter(|e| !used[*e]).find_map(|e| {
                    let far = if edges[e].0 == last { edges[e].1 } else { edges[e].0 };
                    let on = (nodes[far] - nodes[last]).dot(dir) > 0.0
                        && run.iter().skip(1).all(|n| geom::dist_to_segment(nodes[*n], nodes[first], nodes[far]) <= STRAIGHT);
                    on.then_some((e, far))
                });
                let Some((e, far)) = next else { break };
                used[e] = true;
                run.push_back(far);
            }
            run.make_contiguous().reverse();
        }
        if let (Some(&a), Some(&b)) = (run.front(), run.back())
            && nodes[a].dist(nodes[b]) >= SHORTEST
        {
            out.push((nodes[a], nodes[b]));
        }
    }
    out
}

/// A wall that stands already: its line and how thick it is.
#[derive(Clone, Copy, Debug)]
pub struct Standing {
    pub start: P2,
    pub end: P2,
    pub thickness: f64,
    /// How far its centre line is from its line.
    pub centre: P2,
}

/// How far past a standing wall's thickness a mapped line may lie to be that wall's, mm: an outline and the rooms in it are
/// not drawn to the millimetre, and some leave the wall's own thickness between them.
const BESIDE: f64 = 250.0;

/// Where a partition from `far` to `end` ends at a corner of the standing walls, off the point their centre lines cross at: the
/// line from there to it, and a little past. Rooms are measured at the walls' centre lines, and that of the wall across is cut
/// back to the partition's there, which leaves the corner open.
pub fn closing(end: P2, far: P2, standing: &[Standing]) -> Option<(P2, P2)> {
    const PAST: f64 = 30.0;
    let at = |w: &&Standing| w.start.dist(end) < w.thickness || w.end.dist(end) < w.thickness;
    let mut two = standing.iter().filter(at);
    let (v, w) = (two.next()?, two.next()?);
    let corner = geom::line_intersection(v.start + v.centre, v.end + v.centre, w.start + w.centre, w.end + w.centre)?;
    let dir = (end - far).unit();
    let foot = far + dir * (corner - far).dot(dir);
    let off = foot.dist(corner);
    (off > 1.0 && corner.dist(end) <= v.thickness + w.thickness).then(|| (corner, foot + (foot - corner).unit() * PAST - dir * PAST))
}

/// The lines with what stands already left out of them, whole or for the part that runs along it, and the ones that end at a
/// standing wall's face, or a little short of it, brought to its line, as walls meet. An end at a corner of the standing walls
/// stops just inside it: a third wall there would come between the two that join.
pub fn beside(lines: Vec<(P2, P2)>, standing: &[Standing]) -> Vec<(P2, P2)> {
    let along = |(a, b): (P2, P2), w: &Standing| {
        let (u, v) = ((b - a).unit(), (w.end - w.start).unit());
        (u.0 * v.1 - u.1 * v.0).abs() < 0.09
    };
    let near = |p: P2, w: &Standing| geom::dist_to_segment(p, w.start, w.end) <= w.thickness + BESIDE;
    let mut out = Vec::with_capacity(lines.len());
    for (a, b) in lines {
        let (length, dir) = (a.dist(b), (b - a).unit());
        // The parts that run along a standing wall, mm from `a`; one that only touches its end does not.
        let mut taken: Vec<(f64, f64)> = standing
            .iter()
            .filter(|w| along((a, b), w))
            .filter_map(|w| {
                let (s, e) = ((w.start - a).dot(dir), (w.end - a).dot(dir));
                let (from, to) = (s.min(e).max(0.0), s.max(e).min(length));
                let enough = to - from > (w.thickness + BESIDE).min(length * 0.9);
                (enough && near(a + dir * ((from + to) / 2.0), w)).then_some((from, to))
            })
            .collect();
        taken.sort_by(|x, y| x.0.total_cmp(&y.0));
        let scrap = BESIDE + standing.iter().map(|w| w.thickness).fold(0.0, f64::max);
        let mut left = Vec::new();
        let mut from = 0.0;
        for (s, e) in &taken {
            if s - from > scrap {
                left.push((from, *s));
            }
            from = e.max(from);
        }
        if taken.is_empty() || length - from > scrap {
            left.push((from, length));
        }
        let meet = |p: P2, far: P2| {
            let dir = (p - far).unit();
            let met = standing
                .iter()
                .filter(|w| !along((a, b), w) && near(p, w))
                .filter_map(|w| geom::line_intersection(a, b, w.start, w.end).filter(|x| near(*x, w)))
                .filter(|x| x.dist(p) <= 1000.0 && (*x - far).dot(dir) > 100.0)
                .min_by(|x, y| x.dist(p).total_cmp(&y.dist(p)))
                .unwrap_or(p);
            let corner = standing.iter().find(|w| w.start.dist(met) < w.thickness || w.end.dist(met) < w.thickness);
            corner.filter(|w| met.dist(far) > w.thickness).map_or(met, |w| met - dir * (w.thickness / 4.0))
        };
        out.extend(left.into_iter().map(|(s, e)| {
            let (p, q) = (a + dir * s, a + dir * e);
            (meet(p, q), meet(q, p))
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
        vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1), P2(x0, y0)]
    }

    fn total(lines: &[(P2, P2)]) -> f64 {
        lines.iter().map(|(a, b)| a.dist(*b)).sum()
    }

    #[test]
    fn storeys_are_read_as_osm_writes_them() {
        for (text, expected) in [
            ("0", vec![0.0]),
            ("-1", vec![-1.0]),
            ("0.5", vec![0.5]),
            ("1;0", vec![0.0, 1.0]),
            ("0-3", vec![0.0, 1.0, 2.0, 3.0]),
            ("-2--1", vec![-2.0, -1.0]),
            ("-1-1", vec![-1.0, 0.0, 1.0]),
            ("3-1; 1", vec![1.0, 2.0, 3.0]),
            ("-0", vec![0.0]),
        ] {
            assert_eq!(levels(text), expected, "{text}");
        }
        for text in ["", "ground", "-", "--", "1-", "1e999", "nan", "99999", "é-1", "-é"] {
            assert!(levels(text).is_empty(), "{text}: {:?}", levels(text));
        }
        assert_eq!(levels("-200-200").len(), MAX_LEVELS, "capped");
    }

    #[test]
    fn neighbours_share_one_wall_and_walls_run_on_through_what_meets_them() {
        // Two rooms side by side under one as wide as both: the wall between is one, and so is the long one over the two.
        let l = lines(&[ring(0.0, 0.0, 4000.0, 3000.0), ring(4000.0, 0.0, 9000.0, 3000.0), ring(0.0, 3000.0, 9000.0, 8000.0)], &[], &[])
            .unwrap();
        assert_eq!(l.walls.len(), 6, "four round, one across, one between: {:?}", l.walls);
        assert_eq!(total(&l.walls), 2.0 * (9000.0 + 8000.0) + 9000.0 + 3000.0);
        assert!(l.open.is_empty());
    }

    #[test]
    fn a_partition_that_ends_at_an_outer_corner_is_joined_to_where_the_centre_lines_cross() {
        let wall = |start: P2, end: P2, centre: P2| Standing { start, end, thickness: 200.0, centre };
        let standing =
            [wall(P2(0.0, 5000.0), P2(0.0, 9000.0), P2(-100.0, 0.0)), wall(P2(0.0, 5000.0), P2(8000.0, 5000.0), P2(0.0, -100.0))];
        assert_eq!(closing(P2(0.0, 4950.0), P2(0.0, 0.0), &standing), Some((P2(-100.0, 4900.0), P2(30.0, 4870.0))));
        assert_eq!(closing(P2(0.0, 0.0), P2(0.0, 4950.0), &standing), None, "no corner at its other end");
        assert_eq!(closing(P2(-100.0, 4950.0), P2(-100.0, 0.0), &standing), None, "on the crossing itself");
    }

    #[test]
    fn a_line_that_runs_along_a_standing_wall_for_a_part_is_cut_there() {
        // The inner corner of an L: one wall on from it, one across it.
        let wall = |start: P2, end: P2| Standing { start, end, thickness: 200.0, centre: P2(0.0, 0.0) };
        let standing = [wall(P2(0.0, 5000.0), P2(0.0, 9000.0)), wall(P2(0.0, 5000.0), P2(8000.0, 5000.0))];
        let made = beside(vec![(P2(0.0, 0.0), P2(0.0, 9000.0))], &standing);
        assert_eq!(made, [(P2(0.0, 0.0), P2(0.0, 4950.0))], "up to the corner, and not to the point the two walls join at");
        // Wholly along it, a little past it or not: nothing. Only touching its end: whole.
        assert!(beside(vec![(P2(100.0, 5000.0), P2(100.0, 9200.0)), (P2(0.0, 6000.0), P2(0.0, 6100.0))], &standing).is_empty());
        assert_eq!(beside(vec![(P2(0.0, 9100.0), P2(0.0, 12000.0))], &standing).len(), 1);
    }

    #[test]
    fn a_corridor_is_walled_but_where_a_corridor_or_an_area_is_beside_it() {
        let room = ring(0.0, 0.0, 4000.0, 3000.0);
        let (one, two) = (ring(0.0, 3000.0, 9000.0, 5000.0), ring(9000.0, 3000.0, 12000.0, 5000.0));
        let hall = ring(0.0, 5000.0, 9000.0, 9000.0);
        let l = lines(&[room], &[one, two], &[hall]).unwrap();
        // The room's 14 m, 5 m of the first corridor south of it and its west end's 2 m, and three sides of the second.
        assert_eq!(total(&l.walls), 14000.0 + 5000.0 + 2000.0 + 8000.0, "{:?}", l.walls);
        // Between the corridors, and round the hall.
        assert_eq!(total(&l.open), 2000.0 + 26000.0, "{:?}", l.open);
    }

    #[test]
    fn what_a_standing_wall_covers_is_left_out_and_partitions_meet_its_middle() {
        // A 300 thick outer wall inside an outline along y = 0; its middle is at 150.
        let standing = [Standing { start: P2(0.0, 150.0), end: P2(9000.0, 150.0), thickness: 300.0, centre: P2(0.0, 0.0) }];
        let out = beside(vec![(P2(0.0, 0.0), P2(9000.0, 0.0)), (P2(4000.0, 0.0), P2(4000.0, 3000.0))], &standing);
        assert_eq!(out, vec![(P2(4000.0, 150.0), P2(4000.0, 3000.0))]);
        // One mapped a little short of the wall is brought to it; one far from it is left.
        let out = beside(vec![(P2(4000.0, 400.0), P2(4000.0, 3000.0)), (P2(1000.0, 2000.0), P2(5000.0, 2000.0))], &standing);
        assert_eq!(out, vec![(P2(4000.0, 150.0), P2(4000.0, 3000.0)), (P2(1000.0, 2000.0), P2(5000.0, 2000.0))]);
    }

    #[test]
    fn too_many_corners_are_refused() {
        let many: Vec<P2> = (0..=MAX_CORNERS).map(|i| P2(i as f64, 0.0)).collect();
        assert!(lines(&[many], &[], &[]).unwrap_err().contains("corners"));
    }
}
