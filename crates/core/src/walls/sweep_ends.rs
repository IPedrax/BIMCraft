//! A wall sweep's ends and what a pick on a wall hits of its sweeps: what the desktop's Modify | Wall Sweeps needs to pick a
//! sweep, to mark the end Modify Returns would change and to say what that end does now. Read-only: the sweeps are worked out
//! as `sweeps.rs` builds them, and nothing here changes the model.

use super::sweeps::{self, Run, SweepFace, WallSweep};
use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Model, TOL, Wall};
use crate::view3d::P3;

/// Which end of a sweep's piece: at the wall's start, at its end, or at a jamb of a door or window that stops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndKind {
    Start,
    End,
    Jamb,
}

/// An end of one of a wall's sweeps, as it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepEnd {
    /// The sweep's index in the wall's `sweeps`.
    pub sweep: usize,
    pub kind: EndKind,
    /// Where the run stops, at the sweep's origin, before any return shortens it.
    pub at: P3,
    /// The way out of the sweep along its run, in plan, a unit vector: the way a drag lengthens it.
    pub out: P2,
    /// The way out from the wall's face the profile's +x runs, in plan, a unit vector.
    pub across: P2,
    /// The profile's outline standing square to the run at `at`, in the model: the end Modify Returns marks.
    pub outline: Vec<P3>,
    /// Whether nothing mitres with it there, so Modify Returns may return it.
    pub free: bool,
    /// Whether it returns into the wall now.
    pub returned: bool,
}

/// Path of a wall-end grip, with distances measured into the finish face from that wall end.
#[derive(Clone, Copy, Debug)]
pub struct EndPath {
    run: Run,
    reversed: bool,
}

impl EndPath {
    pub fn length(self) -> f64 {
        self.run.length()
    }

    fn reverse(self, distance: f64) -> f64 {
        if self.reversed { self.length() - distance } else { distance }
    }

    /// Point on the finish face at the given offset from the wall end.
    pub fn at(self, offset: f64) -> P2 {
        self.run.at(self.reverse(offset))
    }

    /// Offset from the wall end to the nearest point on the finish face.
    pub fn offset(self, p: P2) -> f64 {
        self.reverse(self.run.station(p)).clamp(0.0, self.length())
    }

    /// Offset from the wall end to where the plan line through `p` along `d` crosses the finish face: of two crossings of a
    /// curved face the one nearer the offset `from`, and past the face's ends, or beside a curve, the place nearest the line.
    /// None for a line that runs along a straight face.
    pub fn on_line(self, p: P2, d: P2, from: f64) -> Option<f64> {
        let d = d.unit();
        let along = self.run.tangent(0.0);
        if !self.run.is_curved() {
            let across = along.cross(d);
            if !across.is_finite() || across.abs() <= 0.01 {
                return None;
            }
            return Some(self.offset(self.run.at(0.0) + along * ((p - self.run.at(0.0)).cross(d) / across)));
        }
        let crossings = self.run.intersections(p, d).map(|t| self.offset(p + d * t));
        crossings.min_by(|a, b| (a - from).abs().total_cmp(&(b - from).abs())).or_else(|| {
            let off = |t: f64| (self.run.at(t) - p).cross(d).abs();
            let stations = self.run.stations(0.0, self.length()).into_iter().filter(|t| off(*t).is_finite());
            stations.min_by(|a, b| off(*a).total_cmp(&off(*b))).map(|t| self.reverse(t))
        })
    }
}

/// The finish path for moving a horizontal sweep's start or end grip.
pub fn end_path(m: &Model, id: Id, i: usize, kind: EndKind) -> Option<EndPath> {
    let w = m.wall(id)?;
    let s = w.sweeps.get(i)?;
    if s.vertical || kind == EndKind::Jamb {
        return None;
    }
    let run = sweeps::run(m, id, w, s, Some(&m.wall_index()))?;
    let reversed = (kind == EndKind::Start) == (s.face == SweepFace::Exterior);
    Some(EndPath { run, reversed })
}

/// Where sweep `s` runs, or would run, along wall `id`'s finish face, seen in plan: a line for each stretch the wall's openings
/// leave it, straight or following a curve. None for a vertical sweep, or one the wall can't have.
pub fn plan_lines(m: &Model, id: Id, s: &WallSweep) -> Vec<Vec<P2>> {
    let Some(w) = m.wall(id).filter(|w| w.slant == 0.0 && !s.vertical && sweeps::on_wall(m, w, s)) else { return Vec::new() };
    let Some((_, [_, _, bottom, top])) = profile(m, s) else { return Vec::new() };
    // A plan lights them on every frame: the walls near by come from the model's index.
    let index = Some(m.wall_index());
    let Some(run) = sweeps::run(m, id, w, s, index.as_deref()) else { return Vec::new() };
    let z = m.base_z(w) + s.height;
    let [first, last] = match s.face {
        SweepFace::Exterior => [s.end_offset, s.start_offset],
        SweepFace::Interior => [s.start_offset, s.end_offset],
    };
    let (first, last) = (first.max(0.0), run.length() - last.max(0.0));
    sweeps::pieces(m, w, run, (z, (z + bottom, z + top)), &sweeps::Cuts::of(m, id, w, index.as_deref()))
        .into_iter()
        .map(|(a, b)| (a.max(first), b.min(last)))
        .filter(|(a, b)| b - a > TOL)
        .map(|(a, b)| run.stations(a, b).into_iter().map(|t| run.at(t)).collect())
        .collect()
}

/// The profile of sweep `s`, placed by its offset and flip: its regions, and its extent out from the face (`lo`, `hi`) and
/// below and above its origin (`bottom`, `top`).
fn profile(m: &Model, s: &WallSweep) -> Option<(Vec<Region>, [f64; 4])> {
    let regions = m.profile_outline(&s.profile, &s.type_name)?.ok()?;
    let regions = crate::family::profile::placed(regions.to_vec(), P2(s.offset, 0.0), 0.0, s.flip);
    let corners = regions.iter().flat_map(|r| r.outer.iter());
    let e = corners.fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN], |[lo, hi, b, t], q| [lo.min(q.0), hi.max(q.0), b.min(q.1), t.max(q.1)]);
    (e[0] <= e[1] && e[2] <= e[3]).then_some((regions, e))
}

/// The ends of wall `id`'s sweeps: each piece's two, in the order the sweeps and their pieces run. None for a wall with no
/// sweeps, or one that can't have them; a vertical sweep has none (it has no returns or offsets).
pub fn ends(m: &Model, id: Id) -> Vec<SweepEnd> {
    let Some(w) = m.wall(id) else { return Vec::new() };
    if w.slant != 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, s) in w.sweeps.iter().enumerate() {
        out.extend(sweep_ends(m, id, w, i, s));
    }
    out
}

fn sweep_ends(m: &Model, id: Id, w: &Wall, i_sweep: usize, s: &WallSweep) -> Vec<SweepEnd> {
    // A vertical sweep has no ends to return, and one its wall doesn't reach isn't built.
    if s.vertical || !sweeps::on_wall(m, w, s) {
        return Vec::new();
    }
    let Some((regions, [_, hi, bottom, top])) = profile(m, s) else { return Vec::new() };
    // Asked on every frame while a sweep is picked: the walls near by come from the model's kept index.
    let index = m.wall_index();
    let index = Some(&*index);
    let Some(run) = sweeps::run(m, id, w, s, index) else { return Vec::new() };
    let length = run.length();
    let z = m.base_z(w) + s.height;
    let before = sweeps::meeting(m, id, s, z, run.at(0.0), true, index, None);
    let after = sweeps::meeting(m, id, s, z, run.at(length), false, index, None);
    // The run's start is the wall's end on the exterior face, its start on the interior.
    let (kind_a, kind_b) = match s.face {
        SweepFace::Exterior => (EndKind::End, EndKind::Start),
        SweepFace::Interior => (EndKind::Start, EndKind::End),
    };
    let flag = |k: EndKind| match k {
        EndKind::Start => s.returns.start,
        EndKind::End => s.returns.end,
        EndKind::Jamb => s.returns.openings,
    };
    let outline = |c: P2, across: P2| -> Vec<P3> {
        regions
            .iter()
            .flat_map(|r| r.outer.iter())
            .map(|q| {
                let p = c + across * q.0;
                [p.0, p.1, z + q.1]
            })
            .collect()
    };
    let depth = hi.max(0.0);
    // As `sweeps::mesh` cuts it: its offsets from the wall's ends, a return's reach at its angle, a mitre only at offset 0.
    let [start_angle, end_angle, openings_angle] = s.returns.angles();
    let angle = |k: EndKind| match k {
        EndKind::Start => start_angle,
        EndKind::End => end_angle,
        EndKind::Jamb => openings_angle,
    };
    let offset = |k: EndKind| match k {
        EndKind::Start => s.start_offset,
        EndKind::End => s.end_offset,
        EndKind::Jamb => 0.0,
    };
    let (first, last) = (offset(kind_a).max(0.0), length - offset(kind_b).max(0.0));
    let mut out = Vec::new();
    for (t0, t1) in sweeps::pieces(m, w, run, (z, (z + bottom, z + top)), &sweeps::Cuts::of(m, id, w, index)) {
        let (t0, t1) = (t0.max(first), t1.min(last));
        if t1 - t0 <= TOL {
            continue;
        }
        let ends = [(t0, true, t0 <= first + TOL), (t1, false, t1 >= last - TOL)];
        let kinds = ends.map(|(_, start, own)| {
            if !own {
                EndKind::Jamb
            } else if start {
                kind_a
            } else {
                kind_b
            }
        });
        let joined = [
            kinds[0] != EndKind::Jamb && first <= TOL && before.is_some(),
            kinds[1] != EndKind::Jamb && last >= length - TOL && after.is_some(),
        ];
        let turns = [0, 1].map(|i| !joined[i] && flag(kinds[i]));
        let reach = [0, 1].map(|i| if turns[i] { depth / angle(kinds[i]).to_radians().sin() } else { 0.0 });
        let room = depth > TOL && t1 - t0 > reach[0] + reach[1] + TOL;
        for (i, (t, start, _)) in ends.into_iter().enumerate() {
            let c = run.at(t);
            let d = run.tangent(t);
            let across = P2(d.1, -d.0);
            out.push(SweepEnd {
                sweep: i_sweep,
                kind: kinds[i],
                at: [c.0, c.1, z],
                out: if start { d * -1.0 } else { d },
                across,
                outline: outline(c, across),
                free: !joined[i],
                returned: turns[i] && room,
            });
        }
    }
    out
}

/// Which of wall `id`'s sweeps holds point `p` (a pick on the wall's surface), within `reach` mm: the nearest if several do.
pub fn which(m: &Model, id: Id, p: P3, reach: f64) -> Option<usize> {
    let w = m.wall(id)?;
    if w.slant != 0.0 || !reach.is_finite() || p.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let reach = reach.clamp(0.0, 1000.0);
    let mut best: Option<(f64, usize)> = None;
    let axis = super::Axis::of(w);
    let point = P2(p[0], p[1]);
    // How far outside a box's span a value lies.
    let gap = |v: f64, from: f64, to: f64| (from - v).max(v - to).max(0.0);
    for (i, s) in w.sweeps.iter().enumerate() {
        let Some((_, [lo, hi, bottom, top])) = profile(m, s) else { continue };
        let Some(run) = sweeps::run(m, id, w, s, Some(&m.wall_index())) else { continue };
        let miss = if s.vertical {
            // Up the face where it stands, the profile's y the wall's own way, from the wall's base to its top.
            let t = run.station(axis.at(s.along, 0.0));
            let d = run.tangent(t);
            let across = P2(d.1, -d.0);
            let q = point - run.at(t);
            gap(q.dot(axis.tangent(s.along)), bottom, top).max(gap(q.dot(across), lo, hi)).max(gap(p[2], m.base_z(w), m.top_z(w)))
        } else {
            let t = run.station(point);
            let d = run.tangent(t);
            let across = P2(d.1, -d.0);
            let q = point - run.at(t);
            let z = m.base_z(w) + s.height;
            let (start, end) = match s.face {
                SweepFace::Exterior => (s.end_offset, run.length() - s.start_offset),
                SweepFace::Interior => (s.start_offset, run.length() - s.end_offset),
            };
            // How far outside the sweep lies, along the finish face, across it, and vertically.
            gap(t, start, end).max(gap(q.dot(across), lo, hi)).max(gap(p[2], z + bottom, z + top))
        };
        if miss <= reach && best.is_none_or(|(m, _)| miss < m) {
            best = Some((miss, i));
        }
    }
    best.map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::{Value, json};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    /// One wall 4 m long east, 3 m high, a door in its middle, and a 100 deep by 200 high band at 1 m on its exterior.
    fn wall_with_door() -> (Session, Id) {
        let mut s = Session::new();
        run(
            &mut s,
            "family",
            json!({"name": "Band", "category": "profile",
                   "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
                   "types": {"Small": {}},
                   "profile": [{"start": [0, 0], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": ["Depth", "Height"]},
                               {"start": ["Depth", "Height"], "end": [0, "Height"]}, {"start": [0, "Height"], "end": [0, 0]}]}),
        );
        let r = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}));
        let id = r["ids"][0].as_u64().unwrap() as Id;
        run(&mut s, "door", json!({"wall": id, "offset": 2000}));
        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 1000}));
        (s, id)
    }

    #[test]
    fn a_door_leaves_four_ends_two_at_jambs_and_returns_mark_them() {
        let (mut s, id) = wall_with_door();
        let e = ends(&s.model, id);
        assert_eq!(e.len(), 4, "{e:?}");
        let kinds: Vec<EndKind> = e.iter().map(|x| x.kind).collect();
        assert_eq!(kinds.iter().filter(|k| **k == EndKind::Jamb).count(), 2, "{kinds:?}");
        assert!(kinds.contains(&EndKind::Start) && kinds.contains(&EndKind::End), "{kinds:?}");
        assert!(e.iter().all(|x| x.free && !x.returned && (x.at[2] - 1000.0).abs() < 1e-6));
        // Each end's outline is the 100 by 200 profile standing at the end: out from the exterior (south, -y) and up.
        for x in &e {
            assert_eq!(x.outline.len(), 4);
            let (zs, ys): (Vec<f64>, Vec<f64>) = x.outline.iter().map(|q| (q[2], q[1])).unzip();
            assert!((zs.iter().cloned().fold(f64::MIN, f64::max) - 1200.0).abs() < 1e-6, "{zs:?}");
            let spread = ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
            assert!((spread - 100.0).abs() < 1e-6, "{ys:?}");
            assert!(x.across.1 > 0.99, "the exterior is the wall's left, north: {:?}", x.across);
        }
        // The wall's start end points west, out of the sweep.
        let start = e.iter().find(|x| x.kind == EndKind::Start).unwrap();
        assert!(start.out.0 < -0.99 && start.at[0].abs() < 1e-6, "{start:?}");
        run(&mut s, "wall_sweep_returns", json!({"wall": id, "sweep": 0, "start": true, "openings": true}));
        let e = ends(&s.model, id);
        assert!(e.iter().all(|x| x.returned == (x.kind != EndKind::End)), "{e:?}");
    }

    #[test]
    fn an_offset_end_moves_in_and_a_vertical_sweep_has_none() {
        let (mut s, id) = wall_with_door();
        run(&mut s, "wall_sweep_extent", json!({"wall": id, "sweep": 0, "start_offset": 300}));
        let e = ends(&s.model, id);
        let start = e.iter().find(|x| x.kind == EndKind::Start).unwrap();
        assert!((start.at[0] - 300.0).abs() < 1e-6, "{start:?}");
        assert_eq!(which(&s.model, id, [100.0, start.at[1] + 50.0, 1100.0], 1.0), None, "cut off there");
        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "vertical": true, "along": 500}));
        assert_eq!(ends(&s.model, id).len(), 4, "the vertical one has no ends of its own");
        // But it is picked where it stands: 500 to 700 along, 100 out from the face, base to top.
        let face_y = start.at[1];
        assert_eq!(which(&s.model, id, [600.0, face_y + 50.0, 2500.0], 1.0), Some(1));
        assert_eq!(which(&s.model, id, [900.0, face_y + 50.0, 2500.0], 1.0), None);
    }

    #[test]
    fn an_end_that_mitres_is_not_free() {
        let mut s = Session::new();
        let (mut t, _) = wall_with_door();
        let band = t.model.families.get("Band").cloned().unwrap();
        let _ = &mut t;
        s.model_mut().families.insert("Band".into(), band);
        let r = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000], [4000, 4000]], "height": 3000}));
        let ids: Vec<Id> = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
        run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
        let e = ends(&s.model, ids[0]);
        assert_eq!(e.len(), 2);
        assert_eq!(e.iter().filter(|x| !x.free).count(), 1, "the corner end mitres: {e:?}");
    }

    #[test]
    fn curved_sweep_ends_and_picks_follow_the_finish_arc() {
        let (mut s, _) = wall_with_door();
        let r = run(&mut s, "wall", json!({"points": [[10000, 0], [14000, 4000]], "height": 3000, "arc": 90}));
        let id = r["ids"][0].as_u64().unwrap() as Id;
        run(&mut s, "door", json!({"wall": id, "offset": 3000}));
        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 1000}));
        run(&mut s, "wall_sweep_extent", json!({"wall": id, "sweep": 0, "start_offset": 600}));
        run(&mut s, "wall_sweep_returns", json!({"wall": id, "sweep": 0, "start": true, "openings": true}));

        let w = s.model.wall(id).unwrap();
        let axis = super::super::Axis::of(w);
        let (face, _) = super::super::faces(&s.model, w);
        let radius = axis.radius().unwrap();
        let at = 600.0 * radius / (radius - face);
        let p = axis.at(at, face);
        let e = ends(&s.model, id);
        assert_eq!(e.len(), 4, "{e:?}");
        let start = e.iter().find(|e| e.kind == EndKind::Start).unwrap();
        assert!(P2(start.at[0], start.at[1]).dist(p) < TOL, "{start:?}");
        assert!(start.out.dot(axis.tangent(at)) < -0.99999, "{start:?}");
        assert!(start.across.dot(axis.tangent(at).perp()) > 0.99999, "{start:?}");
        assert_eq!(e.iter().filter(|e| e.kind == EndKind::Jamb && e.returned).count(), 2, "{e:?}");
        assert!(start.free && start.returned, "{start:?}");

        let at_depth = |station| {
            let p = axis.at(station, face + 50.0);
            [p.0, p.1, 1100.0]
        };
        assert_eq!(which(&s.model, id, at_depth(1400.0), 1.0), Some(0));
        assert_eq!(which(&s.model, id, at_depth(100.0), 1.0), None);

        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "vertical": true, "along": 5000}));
        let p = axis.at(5000.0, face + 50.0) + axis.tangent(5000.0) * 100.0;
        assert_eq!(which(&s.model, id, [p.0, p.1, 2500.0], 1.0), Some(1));
    }

    #[test]
    fn an_end_moves_to_where_a_line_across_the_plan_crosses_its_face() {
        let (mut s, id) = wall_with_door();
        let start = end_path(&s.model, id, 0, EndKind::Start).unwrap();
        let at = |x: f64| start.on_line(P2(x, -5000.0), P2(0.0, 1.0), 0.0).unwrap();
        assert!((at(1200.0) - 1200.0).abs() < 1.0, "{}", at(1200.0));
        assert!(start.on_line(P2(1200.0, -5000.0), P2(0.0, -1.0), 0.0).is_some_and(|v| (v - 1200.0).abs() < 1.0), "either way along");
        assert_eq!(at(-900.0), 0.0, "past the wall's end");
        assert!(start.on_line(P2(0.0, 0.0), P2(1.0, 0.0), 0.0).is_none(), "along the face");
        // From the other end, the rest of it.
        let end = end_path(&s.model, id, 0, EndKind::End).unwrap();
        assert!((end.on_line(P2(1200.0, 0.0), P2(0.0, 1.0), 0.0).unwrap() + at(1200.0) - end.length()).abs() < 1.0);

        // A half circle on a 3 m radius: across it, two places, the one nearer where the end is; beside it, its near side.
        let curved = json!({"points": [[0, 9000], [6000, 9000]], "arc": 180, "height": 3000});
        let id = run(&mut s, "wall", curved)["ids"][0].as_u64().unwrap();
        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 1000}));
        let path = end_path(&s.model, id, 0, EndKind::Start).unwrap();
        let level = path.at(path.length() * 0.25).1;
        let near = |from: f64| path.on_line(P2(-9000.0, level), P2(1.0, 0.0), from).unwrap() / path.length();
        assert!((near(0.0) - 0.25).abs() < 0.01 && (near(path.length()) - 0.75).abs() < 0.01, "{} {}", near(0.0), near(path.length()));
        let top = path.at(path.length() * 0.5).1;
        let beside = if top > 9000.0 { top + 500.0 } else { top - 500.0 };
        assert!((path.on_line(P2(-9000.0, beside), P2(1.0, 0.0), 0.0).unwrap() / path.length() - 0.5).abs() < 0.03);
    }

    #[test]
    fn a_sweep_is_seen_in_plan_as_lines_along_its_face_broken_at_a_door() {
        let (mut s, id) = wall_with_door();
        let lines = |s: &Session| plan_lines(&s.model, id, &s.model.wall(id).unwrap().sweeps[0]);
        let y = ends(&s.model, id)[0].at[1];
        let two = lines(&s);
        assert_eq!(two.len(), 2, "{two:?}");
        assert!(two.iter().flatten().all(|p| (p.1 - y).abs() < TOL), "{two:?}");
        let length = |l: &[Vec<P2>]| l.iter().map(|l| l[0].dist(l[l.len() - 1])).sum::<f64>();
        let whole = length(&two);
        run(&mut s, "wall_sweep_extent", json!({"wall": id, "sweep": 0, "start_offset": 500}));
        assert!((whole - length(&lines(&s)) - 500.0).abs() < 1.0, "cut back with its end");
        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "vertical": true, "along": 5000}));
        assert!(plan_lines(&s.model, id, &s.model.wall(id).unwrap().sweeps[1]).is_empty());
    }

    #[test]
    fn which_finds_the_sweep_a_pick_is_on() {
        let (mut s, id) = wall_with_door();
        run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 2500}));
        // The exterior face is north of the wall; the bands stand out from it.
        let face_y = ends(&s.model, id)[0].at[1];
        assert_eq!(which(&s.model, id, [500.0, face_y + 100.0, 1100.0], 1.0), Some(0));
        assert_eq!(which(&s.model, id, [500.0, face_y + 50.0, 2700.0], 1.0), Some(1));
        assert_eq!(which(&s.model, id, [500.0, face_y, 1800.0], 1.0), None, "between the bands, on the face");
        assert_eq!(which(&s.model, id, [f64::NAN, 0.0, 0.0], 1.0), None);
    }
}
