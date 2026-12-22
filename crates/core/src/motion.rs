//! How a command takes elements: a translation, a turn or a mirror, and what that makes of each kind.

use std::collections::BTreeSet;

use crate::geom::{self, P2};
use crate::ids::{Guid, Id};
use crate::model::{Element, Mass, Model, Ramp, Shaft, Side, heading};
use crate::params::bad;
use crate::units::{degrees, micron};
use crate::walls::Axis;

/// windows face, as a mirror image does.
pub(crate) struct Motion<'a> {
    pub(crate) map: &'a dyn Fn(P2) -> P2,
    pub(crate) slide: Option<P2>,
    pub(crate) mirror: bool,
}

/// The element taken by `mo`. Levels have no place in plan; a door or window on its own goes
/// only along its wall, by a translation, else only with its wall.
pub(crate) fn transformed(c: &str, m: &Model, id: Id, mo: &Motion, with: &BTreeSet<Id>) -> Result<Element, String> {
    let e = m.elements.get(id).cloned().ok_or_else(|| bad(c, format!("no element {id}")))?;
    transform(c, m, e, id, mo, with)
}

/// Element `e`, element `id` of `m` or a detail group's member, taken by `mo`, as [`transformed`].
pub(crate) fn transform(c: &str, m: &Model, mut e: Element, id: Id, mo: &Motion, with: &BTreeSet<Id>) -> Result<Element, String> {
    let f = mo.map;
    let within = |g: Guid| m.elements.id(g).is_some_and(|i| with.contains(&i));
    let category = e.category();
    // Its sketch goes with it, line for line.
    if let Some(lines) = e.sketch_mut() {
        lines.iter_mut().for_each(|l| *l = l.map(f));
    }
    match &mut e {
        Element::Level(_) => return Err(bad(c, format!("level {id} has no place in plan; change its elevation, or add a level"))),
        Element::Sheet(_) => return Err(bad(c, format!("sheet {id} has no place in plan; move the views on it"))),
        Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::PlanView(_) => {
            return Err(bad(c, format!("{category} {id} has no place in plan; move its viewport on its sheet")));
        }
        // A callout moves with its fragment: its boundary, its mark and the region its view shows, together.
        Element::DetailView(v) => {
            let o = f(P2(0.0, 0.0));
            let moved = (f(P2(1.0, 0.0)) - o).dist(P2(1.0, 0.0)) < 1e-9 && (f(P2(0.0, 1.0)) - o).dist(P2(0.0, 1.0)) < 1e-9;
            if mo.mirror || !moved {
                return Err(bad(c, format!("callout {id} moves with its fragment; it can't be turned or mirrored")));
            }
            v.region = [v.region[0] + o, v.region[1] + o];
            v.mark = v.mark.map(|m| m + o);
        }
        Element::ProjectInfo(_) => {
            return Err(bad(c, format!("{id} is the project's information, which has no place in plan; a project has one")));
        }
        // A camera view has a place in plan: its mark. The camera goes as a whole (the plan point of its eye and its
        // target, each keeping its height), so moving, copying, turning or mirroring it keeps it looking the same way.
        Element::View3D(v) => match v.camera {
            Some(cam) => {
                let lift = |p: [f64; 3]| {
                    let q = f(P2(p[0], p[1]));
                    [q.0, q.1, p[2]]
                };
                v.camera = Some(crate::model::ViewCamera { eye: lift(cam.eye), target: lift(cam.target) });
            }
            None => return Err(bad(c, format!("view3d {id} has no place in plan; move its viewport on its sheet"))),
        },
        Element::CadImport(ci) => {
            if mo.mirror {
                return Err(bad(
                    c,
                    format!("CAD import {id} can't be mirrored; mirror it in the program that made the drawing, or turn it"),
                ));
            }
            (ci.at, ci.angle) = turned(f, ci.at, ci.angle);
        }
        Element::Image(im) => {
            // It stands square to the plan: turned, its middle goes round and it stays upright. Mirrored about an upright
            // line it flips left to right, about a level one top to bottom.
            if mo.mirror {
                let (o, x, y) = (f(im.at), f(im.at + P2(1.0, 0.0)), f(im.at + P2(0.0, 1.0)));
                let (ex, ey) = (x - o, y - o);
                if (ex.0 + 1.0).abs() < 1e-6 && (ey.1 - 1.0).abs() < 1e-6 {
                    im.flip_x = !im.flip_x;
                } else if (ex.0 - 1.0).abs() < 1e-6 && (ey.1 + 1.0).abs() < 1e-6 {
                    im.flip_y = !im.flip_y;
                } else {
                    return Err(bad(
                        c,
                        format!("image {id} is mirrored about an upright or a level line only: it stands square to the plan"),
                    ));
                }
            }
            im.at = f(im.at);
        }
        Element::PointCloud(pc) => {
            if mo.mirror {
                return Err(bad(c, format!("point cloud {id} can't be mirrored: a scan is what was measured; move it or turn it")));
            }
            (pc.at, pc.angle) = turned(f, pc.at, pc.angle);
        }
        Element::Text(n) => {
            let (at, angle) = turned(f, n.at, n.angle);
            // A mirrored note still reads the right way round.
            (n.at, n.angle) = (at, if mo.mirror { n.angle } else { angle });
            n.leader = n.leader.map(f);
        }
        Element::Annotation(a) => {
            let (at, angle) = turned(f, a.at, a.angle);
            // A mirrored annotation keeps its lettering readable, as a note does.
            (a.at, a.angle) = (at, if mo.mirror { a.angle } else { angle });
            a.mirrored ^= mo.mirror;
        }
        Element::Table(t) => t.at = f(t.at),
        Element::Spot(sp) => {
            sp.at = f(sp.at);
            sp.end = sp.end.map(f);
        }
        Element::NorthArrow(n) => n.at = f(n.at),
        Element::DetailLine(l) => l.curve = l.curve.map(|p| micron(f(p))),
        // Its sketch went with it, above; its pattern goes too.
        Element::FilledRegion(r) => (r.pattern_origin, r.pattern_angle) = turned(f, r.pattern_origin, r.pattern_angle),
        // Its members go with it; a mirror image is its type's, flipped.
        Element::DetailGroup(g) => {
            (g.at, g.angle) = turned(f, g.at, g.angle);
            g.mirrored ^= mo.mirror;
        }
        Element::ModelGroup(g) => {
            (g.at, g.angle) = turned(f, g.at, g.angle);
            g.mirrored ^= mo.mirror;
        }
        Element::RepeatingDetail(r) => {
            (r.start, r.end) = (f(r.start), f(r.end));
            r.mirrored ^= mo.mirror;
        }
        // A link is moved and turned as a whole; its file stays as it is.
        // Placed by base points or shared coordinates, where it stands is worked out, never moved by hand.
        Element::Link(l) if !l.by.is_default() => {
            return Err(bad(
                c,
                format!(
                    "link `{}` stands by {}, worked out each time: `modify` it with `by: manual` (and `at`, `angle`) to place it by hand",
                    l.name,
                    if l.by == crate::link::By::Shared { "shared coordinates" } else { "base points" }
                ),
            ));
        }
        Element::Link(l) => (l.at, l.angle) = turned(f, l.at, l.angle),
        Element::Viewport(v) if mo.mirror => {
            return Err(bad(c, "a viewport is turned, not mirrored: use rotate"));
        }
        Element::Viewport(v) => {
            let (at, angle) = turned(f, v.at, v.angle);
            (v.at, v.angle) = (at, crate::model::normalize_angle(angle));
        }
        Element::Column(col) | Element::StructuralColumn(col) | Element::Footing(col) => {
            (col.at, col.angle) = turned(f, col.at, col.angle);
            // Its right still faces along its angle, the image of what it faced; its front and back trade places in the mirror.
            if mo.mirror {
                crate::paint::swap_faces(&mut col.params, &[("front", "back")]);
            }
        }
        // A run keeps its heights at its ends; its section is the same either way round.
        crate::model::run_arm!(r) => (r.start, r.end) = (f(r.start), f(r.end)),
        // A shared nested instance goes with its host, worked out again from it; never on its own.
        Element::Nested(n) => {
            if !within(n.host) {
                return Err(bad(
                    c,
                    format!("element {id} is part of component {}: move its host, or the instance in its family", m.shown(n.host)),
                ));
            }
        }
        // A mirror image is the family's, flipped. A tilt is taken before `angle`, which the mirror reflects across its own
        // line, so what is left of it is a reflection across the family's x and z: its directions' y the other way.
        Element::Component(cp) => {
            (cp.at, cp.angle) = turned(f, cp.at, cp.angle);
            cp.mirrored ^= mo.mirror;
            if let (true, Some(t)) = (mo.mirror, &mut cp.tilt) {
                t.iter_mut().for_each(|v| v[1] = -v[1]);
            }
        }
        // A mirror image turns the other way at its landings.
        Element::Stair(st) => {
            (st.start, st.angle) = turned(f, st.start, st.angle);
            // One drawn along a path goes with it, point by point; a mirror image's arcs and corners turn the other way.
            for seg in &mut st.path {
                seg.to = f(seg.to);
                if mo.mirror {
                    seg.arc = -seg.arc + 0.0;
                }
            }
            // One drawn by hand goes with it, riser by riser.
            for step in &mut st.sketch {
                step.riser = [f(step.riser[0]), f(step.riser[1])];
                step.outline = step.outline.iter().map(|q| f(*q)).collect();
                if mo.mirror {
                    step.riser.swap(0, 1);
                }
            }
            // And stands to the other side of its line.
            if mo.mirror {
                st.landings.iter_mut().for_each(|l| l.turn = -l.turn + 0.0);
                st.offset = -st.offset + 0.0;
                st.line = match st.line {
                    crate::model::StairLine::Left => crate::model::StairLine::Right,
                    crate::model::StairLine::Right => crate::model::StairLine::Left,
                    line => line,
                };
            }
        }
        Element::Ramp(Ramp { start, angle, landings, path, .. }) => {
            (*start, *angle) = turned(f, *start, *angle);
            path.iter_mut().for_each(|s| s.to = f(s.to));
            if mo.mirror {
                landings.iter_mut().for_each(|l| l.turn = -l.turn + 0.0);
                path.iter_mut().for_each(|s| s.arc = -s.arc + 0.0);
            }
        }
        Element::Railing(rl) => match rl.host {
            // Its stair's or ramp's, mirrored, its sides swap.
            Some(h) if within(h) => {
                if mo.mirror {
                    rl.side = rl.side.map(other_side);
                }
            }
            Some(_) => return Err(bad(c, format!("railing {id} goes only with its stair or ramp; select that too"))),
            None => rl.path.iter_mut().for_each(|q| *q = f(*q)),
        },
        // Its edges keep their numbers, its gables with them; a mirror image sweeps the other way.
        Element::Roof(r) => {
            r.boundary.iter_mut().chain(r.courtyards.iter_mut().flatten()).chain(r.openings.iter_mut().flatten()).for_each(|q| *q = f(*q));
            // A flat one's shape goes with it, each point at its height.
            r.shape.points.iter_mut().for_each(|x| x.at = f(x.at));
            r.shape.lines.iter_mut().for_each(|l| (l.a, l.b) = (f(l.a), f(l.b)));
            if let Some(x) = &mut r.extrusion {
                x.line = x.line.map(&f);
                if mo.mirror {
                    (x.from, x.to) = (-x.to, -x.from);
                }
            }
        }
        // A mirror image runs back the other way, so its exterior side is the mirror image of the old one.
        Element::Wall(w) => {
            (w.start, w.end) = if mo.mirror { (f(w.end), f(w.start)) } else { (f(w.start), f(w.end)) };
            // Its end caps' paint goes with them: what was painted on its start is now at its end.
            if mo.mirror {
                crate::paint::swap_faces(&mut w.params, &[("start", "end")]);
            }
            // Its sweeps, the mirror image of where they were: from the other end, on the face that is the image of theirs.
            if mo.mirror {
                let length = Axis::of(w).length();
                w.sweeps = w.sweeps.iter().map(|sw| sw.reversed(length, false)).collect();
            }
        }
        Element::Grid(g) => (g.start, g.end) = (f(g.start), f(g.end)),
        // Its line goes as a grid's, each end keeping its height; its `up` turns with it (a mirror image's too).
        Element::RefPlane(rp) => {
            let lift = |p: [f64; 3]| {
                let q = f(P2(p[0], p[1]));
                [q.0, q.1, p[2]]
            };
            // A direction, taken a long way out so the micron a point is kept to costs it nothing.
            const FAR: f64 = 1e6;
            let o = f(P2(0.0, 0.0));
            let up = f(P2(rp.up[0] * FAR, rp.up[1] * FAR));
            rp.up = [(up.0 - o.0) / FAR, (up.1 - o.1) / FAR, rp.up[2]];
            (rp.start, rp.end) = (lift(rp.start), lift(rp.end));
        }
        Element::RoomSeparator(rs) => (rs.start, rs.end) = (f(rs.start), f(rs.end)),
        Element::PropertyLine(pl) => pl.points.iter_mut().for_each(|q| *q = f(*q)),
        Element::PlantingArea(a) => a.boundary.iter_mut().for_each(|q| *q = f(*q)),
        // Its corners go in plan, at the heights they have; its triangles are read either way round.
        Element::Toposurface(t) => t.points.iter_mut().for_each(|p| {
            let q = f(P2(p[0], p[1]));
            (p[0], p[1]) = (q.0, q.1);
        }),
        // Its outline goes; what is on it keeps its own place and follows its new boundary (`scope_box::keep`).
        Element::ScopeBox(b) => {
            b.outline.iter_mut().for_each(|q| *q = micron(f(*q)));
            if mo.mirror {
                b.outline.reverse();
            }
        }
        Element::Rebar(rb) => {
            for q in &mut rb.path {
                let moved = f(P2(q[0], q[1]));
                (q[0], q[1]) = (moved.0, moved.1);
            }
        }
        Element::Floor(fl) => {
            fl.boundary.iter_mut().chain(fl.openings.iter_mut().flatten()).for_each(|q| *q = f(*q));
            // A mirror turns the outline clockwise; floors keep theirs counter-clockwise.
            if mo.mirror {
                fl.boundary.reverse();
            }
            fl.arrow = fl.arrow.map(|a| a.map(f));
            (fl.pattern_origin, fl.pattern_angle) = turned(f, fl.pattern_origin, fl.pattern_angle);
            // Its shape's points and lines go with it, each at its height.
            fl.shape.points.iter_mut().for_each(|x| x.at = f(x.at));
            fl.shape.lines.iter_mut().for_each(|l| (l.a, l.b) = (f(l.a), f(l.b)));
        }
        Element::Ceiling(cl) => {
            cl.boundary.iter_mut().chain(cl.openings.iter_mut().flatten()).for_each(|q| *q = f(*q));
            if mo.mirror {
                cl.boundary.reverse();
            }
        }
        Element::Toposolid(t) => {
            // A mirror turns the outline clockwise; a toposolid keeps it, and its holes, counter-clockwise.
            for ring in std::iter::once(&mut t.boundary).chain(t.openings.iter_mut()) {
                ring.iter_mut().for_each(|q| *q = f(*q));
                if mo.mirror {
                    ring.reverse();
                }
            }
            t.shape.points.iter_mut().for_each(|x| x.at = f(x.at));
            t.shape.lines.iter_mut().for_each(|l| (l.a, l.b) = (f(l.a), f(l.b)));
            t.labels.iter_mut().for_each(|l| (l.a, l.b) = (f(l.a), f(l.b)));
            // Its top's pattern goes with it: turned as the element turns, moved as its origin moves.
            (t.pattern_origin, t.pattern_angle) = turned(f, t.pattern_origin, t.pattern_angle);
        }
        Element::Shaft(Shaft { boundary, openings, .. }) => {
            for ring in std::iter::once(boundary).chain(openings.iter_mut()) {
                ring.iter_mut().for_each(|q| *q = f(*q));
                if mo.mirror {
                    ring.reverse();
                }
            }
        }
        Element::Mass(Mass { boundary, top, .. }) => {
            // Keep the first counter-clockwise corner of each blend outline fixed when reversing direction.
            // Reversing both whole rings would pair their last corners, changing the shape.
            let blend = mo.mirror && top.as_ref().is_some_and(|t| t.len() != boundary.len());
            let clockwise = blend && geom::area(boundary) < 0.0;
            for ring in std::iter::once(boundary).chain(top.as_mut()) {
                ring.iter_mut().for_each(|q| *q = f(*q));
                if mo.mirror {
                    ring.reverse();
                    if blend && !ring.is_empty() {
                        if clockwise {
                            ring.rotate_left(1);
                        } else {
                            ring.rotate_right(1);
                        }
                    }
                }
            }
        }
        // A frozen room's boundary goes with it.
        Element::Room(r) => {
            r.point = f(r.point);
            if let Some(k) = &mut r.kept {
                k.map(f);
            }
        }
        Element::Door(o) | Element::Window(o) if !within(o.host) => match (mo.slide, m.wall(o.host)) {
            (Some(by), Some(w)) => o.offset += by.dot((w.end - w.start).unit()),
            _ => return Err(bad(c, format!("{category} {id} turns and mirrors only with its wall; select the wall too"))),
        },
        Element::Door(_) | Element::Window(_) => {}
        Element::Dimension(d) => d.at = f(d.at),
        // In plan, its points and edges; their heights stay.
        Element::Dimension3D(d) => {
            let flat = |q: &mut [f64; 3]| {
                let P2(x, y) = f(P2(q[0], q[1]));
                (q[0], q[1]) = (x, y);
            };
            flat(&mut d.at);
            for r in &mut d.refs {
                flat(&mut r.at);
                if let Some(e) = &mut r.edge {
                    e.iter_mut().for_each(flat);
                }
            }
        }
        // A tag's place hangs on its door or window's: see `relocate` and `duplicate`.
        Element::Tag(_) => {}
        // A circuit has no place: it follows its board and its devices.
        Element::Circuit(_) => {}
        Element::Section(v) | Element::Elevation(v) => {
            (v.start, v.end, v.mark) = (f(v.start), f(v.end), v.mark.map(|q| micron(f(q))));
            // A mirror image of it looks the mirrored way round: to the left of its line again.
            if mo.mirror {
                std::mem::swap(&mut v.start, &mut v.end);
            }
            // The line an elevation looks at goes with it when it is carried along with other things; taken on its own
            // (or with other marks), the line stays and it looks at it from where it comes to stand.
            let marks = |id: &Id| matches!(m.elements.get(*id), Some(Element::Section(_) | Element::Elevation(_)));
            if !with.iter().all(marks) {
                v.reference = v.reference.map(|[a, b]| [micron(f(a)), micron(f(b))]);
            }
            crate::elevation::settle(v);
        }
        // A member's axis and section directions go with it; its heights stay.
        Element::FramingMember(mb) => {
            let lift = |p: [f64; 3]| {
                let q = f(P2(p[0], p[1]));
                [q.0, q.1, p[2]]
            };
            const FAR: f64 = 1e6;
            let o = f(P2(0.0, 0.0));
            let dir = |v: [f64; 3]| {
                let q = f(P2(v[0] * FAR, v[1] * FAR));
                [(q.0 - o.0) / FAR, (q.1 - o.1) / FAR, v[2]]
            };
            (mb.start, mb.end) = (lift(mb.start), lift(mb.end));
            mb.width_axis = dir(mb.width_axis);
            mb.depth_axis = dir(mb.depth_axis);
        }
        // A system's path, contour, holes and box go with it; its host stays where it is.
        Element::FramingSystem(sys) => {
            if let Some(path) = &mut sys.path {
                *path = path.map(f);
            }
            if let Some(outline) = &mut sys.outline {
                outline.iter_mut().for_each(|q| *q = f(*q));
                if mo.mirror {
                    outline.reverse();
                }
            }
            for hole in &mut sys.holes {
                hole.iter_mut().for_each(|q| *q = f(*q));
                if mo.mirror {
                    hole.reverse();
                }
            }
            if let Some(at) = &mut sys.at {
                let q = f(P2(at[0], at[1]));
                *at = [q.0, q.1];
            }
            if let Some([lo, hi]) = &mut sys.envelope {
                let a = f(P2(lo[0], lo[1]));
                let b = f(P2(hi[0], hi[1]));
                *lo = [a.0.min(b.0), a.1.min(b.1), lo[2]];
                *hi = [a.0.max(b.0), a.1.max(b.1), hi[2]];
            }
        }
    }
    Ok(e)
}

pub(crate) fn other_side(s: Side) -> Side {
    match s {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// Where `f` takes a point and the way `angle` degrees points from it.
fn turned(f: &dyn Fn(P2) -> P2, at: P2, angle: f64) -> (P2, f64) {
    let (a, b) = (f(at), f(at + heading(angle) * 1000.0));
    (a, degrees((b.1 - a.1).atan2(b.0 - a.0).to_degrees()))
}
