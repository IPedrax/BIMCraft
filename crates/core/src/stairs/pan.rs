//! A steel pan stair: treads and landings that are pans of bent sheet, filled level with their edge, risers of plate leaning
//! out to the nosing over them, and side stringers that are channels with their toes turned out.

use super::treads::{Frame, upright};
use super::{Layout, Nosing, Pad, PartKind, Role, Run, Shape, Solid, Solid3, all_nosings, ccw, run_stringers};
use crate::geom::P2;
use crate::model::{Model, Stair, StairType, StringerSide};
use crate::walls::Plane;

/// Whether a type's pans and channels can be made, saying what to change where they can't.
pub fn check(t: &StairType) -> Result<(), String> {
    if (t.stringer_web > 0.0) != (t.stringer_flange > 0.0) {
        return Err(
            "a channel stringer has both a `stringer_web` and a `stringer_flange`; give it both, or 0 for both (a plain stringer)".into()
        );
    }
    if let (Some((web, flange)), Some((width, depth))) = (t.channel(), t.side_stringers())
        && (web >= width || 2.0 * flange >= depth)
    {
        return Err(format!(
            "a web {web} mm thick and flanges {flange} mm thick don't fit in a stringer {width} by {depth} mm; make them thinner, or the \
             `stringer_width` and `stringer_depth` more"
        ));
    }
    if !t.pans() {
        return Ok(());
    }
    if t.pan >= t.tread() {
        return Err(format!(
            "its `pan`, {} mm thick, leaves no room for its fill: `tread_thickness`, {} mm, is the pan and its fill together",
            t.pan,
            t.tread()
        ));
    }
    if [t.left_stringer, t.right_stringer].iter().any(|s| *s != StringerSide::Closed) {
        return Err("a steel pan (`pan`) stands between closed stringers: make `left_stringer` and `right_stringer` \"closed\"".into());
    }
    let bare = !t.finish_profile.is_square() && t.tread_cover <= 0.0;
    for (what, given) in [
        ("nosing_return", t.nosing_return > 0.0),
        ("nosing_cove", t.nosing_cove > 0.0),
        ("nosing_profile", t.nosing_profile.is_some()),
        ("cove_profile", t.cove_profile.is_some()),
        ("riser_cover", t.riser_cover > 0.0),
        ("finish_profile", bare),
    ] {
        if given {
            return Err(format!(
                "a steel pan (`pan`) has a plate for its riser and its nosing, and takes no `{what}`: take one of them off"
            ));
        }
    }
    Ok(())
}

/// The part of convex `ring` whose points are no farther than `most` along `way`.
fn within(ring: &[P2], way: P2, most: f64) -> Vec<P2> {
    let mut out = Vec::new();
    for (a, b) in crate::geom::ring_edges(ring) {
        let (da, db) = (a.dot(way) - most, b.dot(way) - most);
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// A piece of a side stringer `width` wide whose outside is toward `out`, as its type has it: whole, or a `channel`'s web
/// against the treads and its flanges out from that. One cut level at the floor has no flange there.
pub(super) fn section(whole: Solid3, out: P2, width: f64, channel: Option<(f64, f64)>) -> Vec<Solid3> {
    let Some((web, flange)) = channel.filter(|(web, _)| *web < width) else { return vec![whole] };
    let (ring, low, high) = whole;
    let outside = ring.iter().map(|q| q.dot(out)).fold(f64::NEG_INFINITY, f64::max);
    let line = outside - width + web;
    let (back, toes) = (within(&ring, out, line), within(&ring, out * -1.0, -line));
    let mut made = vec![(back, low, high)];
    // As thick square to the slope.
    let thick = flange * (1.0 + high.g.dot(high.g)).sqrt();
    let down = |p: &Plane, by: f64| Plane { z: p.z - by, g: p.g };
    let clear = toes.iter().all(|q| high.at(*q) - low.at(*q) > 2.0 * thick);
    if clear {
        made.push((toes.clone(), down(&high, thick), high));
        if (low.g - high.g).length() < 1e-9 {
            made.push((toes, low, down(&low, -thick)));
        }
    } else {
        // Where it runs out at the floor there is no room between the flanges.
        made.push((toes, low, high));
    }
    made.retain(|(ring, ..)| ring.len() >= 3 && crate::geom::area(ring).abs() > 1e-6);
    made
}

/// A solid of a ring in plan between two heights as a mesh, which has a material of its own in every view.
fn filled(ring: Vec<P2>, low: f64, high: f64) -> Shape {
    let plain = (ring, Plane::flat(low), Plane::flat(high));
    Shape::Mesh { tris: crate::railings::prism_tris(&plain.0, &plain.1, &plain.2), plain }
}

/// Landing `pad`'s outline, counter-clockwise, as far as the stringers round it: moved in by their width along each stretch of
/// an edge that has one, the whole edge or a part.
fn framed(l: &Layout, pad: &Pad, t: &StairType) -> Vec<P2> {
    let ring = ccw(pad.ring.clone());
    let Some((width, _)) = t.side_stringers().filter(|_| t.landing_stringers) else { return ring };
    let round = super::landing_stringers(l, pad, width);
    let mut made = Vec::new();
    for (a, b) in crate::geom::ring_edges(&ring) {
        made.push(a);
        let u = (b - a).unit();
        let on = |q: P2| (q - a).cross(u).abs() < 1e-3 && (q - a).dot(u) > -1e-3 && (q - b).dot(u) < 1e-3;
        for ((c, inner_c), (d, inner_d)) in round.iter().filter(|((c, _), (d, _))| on(*c) && on(*d) && (*d - *c).dot(u) > 0.0) {
            made.extend([*c, *inner_c, *inner_d, *d]);
        }
    }
    let made = without_spurs(made);
    if made.len() >= 3 && crate::geom::area(&made) > 1.0 { made } else { ring }
}

/// `ring` without the corners it turns no way at, and those it goes out to and straight back from.
fn without_spurs(mut ring: Vec<P2>) -> Vec<P2> {
    loop {
        let n = ring.len();
        let idle = (0..n).find(|i| match (ring.get((i + n - 1) % n), ring.get(*i), ring.get((i + 1) % n)) {
            (Some(a), Some(b), Some(c)) => a.dist(*b) < 1e-3 || (*b - *a).unit().cross(*c - *b).abs() < 1e-3,
            _ => false,
        });
        match idle {
            Some(i) if n > 3 => _ = ring.remove(i),
            _ => return ring,
        }
    }
}

/// The inner faces of the closed stringers along tread `pad`'s sides (a winder's, round an arc, a spiral's), each a point of
/// it and the way in from there: a side is an edge no step or landing goes on from.
pub(super) fn held(l: &Layout, nosings: &[Nosing], pad: &Pad, t: &StairType) -> Vec<(P2, P2)> {
    let closed = [t.left_stringer, t.right_stringer].iter().all(|s| *s == StringerSide::Closed);
    let Some((width, _)) = t.side_stringers().filter(|_| closed && pad.tread) else { return Vec::new() };
    let width = width.min(l.width / 2.0);
    let on = |a: P2, b: P2, (c, d): (P2, P2)| crate::geom::dist_to_segment(a, c, d) < 1.0 && crate::geom::dist_to_segment(b, c, d) < 1.0;
    let ends = l.runs.iter().flat_map(|r| {
        let n = r.u.perp() * (r.width / 2.0);
        [(r.start - n, r.start + n), (r.end() - n, r.end() + n)]
    });
    let met: Vec<(P2, P2)> = ends
        .chain(nosings.iter().map(|s| (s.a, s.b)))
        .chain(l.pads.iter().filter(|p| !std::ptr::eq(*p, pad) && (p.z - pad.z).abs() < 1.0).flat_map(|p| crate::geom::ring_edges(&p.ring)))
        .collect();
    let c = crate::geom::centroid(&pad.ring);
    crate::geom::ring_edges(&pad.ring)
        .filter(|(a, b)| a.dist(*b) > 1.0 && !met.iter().any(|e| on(*a, *b, *e)))
        .map(|(a, b)| {
            let n = (b - a).unit().perp();
            let n = if n.dot(c - a) < 0.0 { n * -1.0 } else { n };
            (a + n * width, n)
        })
        .collect()
}

/// What of `a` to `b` is on the inner side of every one of `faces`.
fn between(mut a: P2, mut b: P2, faces: &[(P2, P2)]) -> (P2, P2) {
    for (p, n) in faces {
        let (da, db) = ((a - *p).dot(*n), (b - *p).dot(*n));
        if da < 0.0 && db > 0.0 {
            a = a + (b - a) * (da / (da - db));
        } else if db < 0.0 && da > 0.0 {
            b = a + (b - a) * (da / (da - db));
        }
    }
    (a, b)
}

/// A steel pan stair's treads, risers and landings: each tread's sheet and its fill, the plate under its front edge, and the
/// landings' sheet and fill.
pub(super) fn build(m: &Model, st: &Stair, t: &StairType, l: &Layout, floors: &[f64]) -> Vec<Solid> {
    let mut out = Vec::new();
    let (deep, sheet, fin) = (t.tread(), t.pan, t.tread_cover.max(0.0));
    let on_floor = |z: f64| floors.iter().any(|f| (f - z).abs() < 1e-6);
    for run in &l.runs {
        let half = run.width / 2.0 - run_stringers(run, t).map_or(0.0, |(w, _)| w);
        if half > 1e-6 && run.risers > 0 {
            flight(&mut out, run, t, half, st.tread, on_floor(run.z.0));
        }
    }
    // The landings and the treads no run has (winders, round an arc, a spiral's): flat pans. A tread level with the floor is it.
    let base = m.stair_span(st).0;
    let nosings = all_nosings(m, st, l);
    for pad in l.pads.iter().filter(|p| !p.tread || p.z > base + 1e-6) {
        let kind = if pad.tread { PartKind::Runs } else { PartKind::Landings };
        let top = pad.z - fin;
        let low = (top - deep).max(base);
        if top - low <= sheet {
            continue;
        }
        // Inside the stringers round it, where it has them.
        let ring = if pad.tread {
            let inside = |ring: Vec<P2>, (p, n): &(P2, P2)| crate::geom::clip(&ring, |q| (q - *p).dot(*n));
            held(l, &nosings, pad, t).iter().fold(ccw(pad.ring.clone()), inside)
        } else {
            framed(l, pad, t)
        };
        if ring.len() < 3 {
            continue;
        }
        out.push(Solid { kind, role: Role::Body, shape: Shape::Prism(ring.clone(), Plane::flat(low), Plane::flat(low + sheet)) });
        out.push(Solid { kind, role: Role::Fill, shape: filled(ring, low + sheet, top) });
    }
    // Under those treads' front edges, the plate, standing just before the pan; with open risers, the pan's edge.
    let plate = if t.riser_thickness > 0.0 { t.riser_thickness } else { sheet };
    for s in &nosings {
        let top = s.z - fin;
        let foot = s.z - s.rise;
        let low = match t.riser_thickness > 0.0 {
            false => top - deep,
            true if on_floor(foot) => foot,
            true => foot - fin,
        };
        // Between the stringers of the treads it stands between.
        let on = |p: &&Pad| {
            let near = |q: P2| crate::geom::ring_edges(&p.ring).any(|(c, d)| crate::geom::dist_to_segment(q, c, d) < 1.0);
            p.tread && near(s.a) && near(s.b)
        };
        let faces: Vec<(P2, P2)> = l.pads.iter().filter(on).flat_map(|p| held(l, &nosings, p, t)).collect();
        let (a, b) = between(s.a, s.b, &faces);
        if top - low < 1.0 || a.dist(b) < 1.0 {
            continue;
        }
        let ring = ccw(vec![a, b, b + s.out * plate, a + s.out * plate]);
        out.push(Solid { kind: PartKind::Risers, role: Role::Body, shape: Shape::Prism(ring, Plane::flat(low), Plane::flat(top)) });
    }
    out
}

/// One straight flight's pans and risers, `half` out from its middle to the stringers.
fn flight(out: &mut Vec<Solid>, run: &Run, t: &StairType, half: f64, tread: f64, on_floor: bool) {
    let f = Frame(run);
    let (deep, sheet, fin) = (t.tread(), t.pan, t.tread_cover.max(0.0));
    let each = (run.z.1 - run.z.0) / f64::from(run.risers);
    let going = if run.risers > 1 { run.going() } else { tread };
    let closed = t.riser_thickness > 0.0;
    let plate = if closed { t.riser_thickness } else { sheet };
    let mut add = |kind: PartKind, role: Role, side: &[(f64, f64)]| {
        let tris = upright(&f, side, -half, half);
        if tris.is_empty() {
            return;
        }
        let far = |by: fn(&(f64, f64)) -> f64| side.iter().map(by).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((x0, x1), (z0, z1)) = (far(|q| q.0), far(|q| q.1));
        let plain = (f.ring(&[(x0, -half), (x1, -half), (x1, half), (x0, half)]), Plane::flat(z0), Plane::flat(z1));
        out.push(Solid { kind, role, shape: Shape::Mesh { tris, plain } });
    };
    for k in 1..=run.risers {
        let last = k == run.risers;
        let line = f64::from(k - 1) * going;
        // The last riser stands at the end of the run, however its goings add up.
        let line = if last { run.length } else { line };
        let back = if last { line } else { line + going };
        let top = run.z.0 + f64::from(k) * each - fin;
        // What the riser stands on: the floor, or the step under it, its finish aside.
        let foot = if k == 1 && on_floor { run.z.0 } else { top - each };
        // The plate's face at height `z`: out by the nosing at its top, on the riser's line at its foot and under it.
        let face = |z: f64| line - t.nosing.max(0.0) * ((z - foot) / (top - foot).max(1e-6)).clamp(0.0, 1.0);
        let bottom = top - deep;
        // Behind a landing's or a floor's edge there is no room for the last one's top where it doesn't lean out past it.
        let head = if last && face(bottom) + plate > line { bottom } else { top };
        let low = match (closed, k == 1 && on_floor) {
            (false, _) => bottom,
            (true, true) => foot,
            // Down behind the pan under it.
            (true, false) => foot - deep,
        };
        if head - low > 1e-6 {
            let mut side = vec![(face(low), low), (face(low) + plate, low)];
            let bend = foot > low + 1e-6 && foot < head - 1e-6 && t.nosing > 0.0;
            if bend {
                side.push((face(foot) + plate, foot));
            }
            side.extend([(face(head) + plate, head), (face(head), head)]);
            if bend {
                side.push((face(foot), foot));
            }
            add(PartKind::Risers, Role::Body, &side);
        }
        // The pan's sheet and its fill, from the plate back to the next riser; over the last riser, to the landing's edge.
        let kind = if last { PartKind::Landings } else { PartKind::Runs };
        let (z0, z1) = (bottom, bottom + sheet);
        if head < top || back - (face(z0) + plate) <= 1e-6 {
            continue;
        }
        add(kind, Role::Body, &[(face(z0) + plate, z0), (back, z0), (back, z1), (face(z1) + plate, z1)]);
        add(kind, Role::Fill, &[(face(z1) + plate, z1), (back, z1), (back, top), (face(top) + plate, top)]);
    }
}
